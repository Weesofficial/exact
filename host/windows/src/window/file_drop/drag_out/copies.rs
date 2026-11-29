//! A drag's copies (LLP 1094.000 D20): each `app:/` file, each file offered
//! under a name of its own (D14) and each shipped file with no path of its
//! own, copied into a folder of the drag's under the system's temporary
//! folder on a thread of their own as the drag begins, so no receiver is
//! handed the app's own file and no call to the data object waits for them.
//! A copy stays when the drag ends, since Explorer may read it after the
//! drop; a drag's folder from more than a day ago is swept at the next.

use exact_painted::{image::Assets, picker::AppFiles};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime},
};

/// A drag's file: its entry, the name it is offered under, and its own path
/// when a receiver may be handed that path itself.
#[derive(Clone)]
pub(super) struct Dragged {
    pub entry: String,
    pub name: String,
    pub own: Option<PathBuf>,
}

impl Dragged {
    /// `entry` offered as `name`: a shipped file at its own path when it
    /// keeps its own name, else one the drag copies.
    pub fn of(entry: &str, name: &str, assets: &Assets) -> Dragged {
        let own_name = entry.rsplit('/').next().unwrap_or(entry);
        let own = (!entry.starts_with("app:/") && name == own_name)
            .then(|| assets.path(entry))
            .flatten();
        Dragged {
            entry: entry.into(),
            name: name.into(),
            own,
        }
    }
}

/// The copies, made once; each `(entry, name)`'s path when its copy is done.
#[derive(Default)]
pub(super) struct Copies {
    done: AtomicBool,
    paths: Mutex<HashMap<(String, String), PathBuf>>,
    failed: Mutex<Vec<String>>,
}

impl Copies {
    /// Copy each of `files` that has no own path, on a thread of its own.
    pub fn start(files: &[Dragged], assets: &Assets, app: Option<AppFiles>) -> Arc<Copies> {
        let copies = Arc::new(Copies::default());
        let wanted: Vec<Dragged> = files.iter().filter(|f| f.own.is_none()).cloned().collect();
        if wanted.is_empty() {
            copies.done.store(true, Ordering::Release);
            return copies;
        }
        let (made, assets) = (copies.clone(), assets.clone());
        let copy = move || {
            let result = folder().map(|folder| {
                for (n, file) in wanted.iter().enumerate() {
                    match copy_one(&folder.join(n.to_string()), file, &assets, app.as_ref()) {
                        Ok(path) => {
                            made.paths
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert((file.entry.clone(), file.name.clone()), path);
                        }
                        Err(why) => {
                            made.fail(format!("drag: {} was not copied: {why}", file.entry))
                        }
                    }
                }
            });
            if let Err(e) = result {
                made.fail(format!("drag: its files were not copied: {e}"));
            }
            made.done.store(true, Ordering::Release);
        };
        if let Err(e) = std::thread::Builder::new()
            .name("exact-drag-copies".into())
            .spawn(copy)
        {
            copies.fail(format!("drag: its files were not copied: {e}"));
            copies.done.store(true, Ordering::Release);
        }
        copies
    }

    fn fail(&self, why: String) {
        self.failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(why);
    }

    /// Whether every copy is made, or failed.
    pub fn done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Where `file` is, once its copy is done or when it has its own path.
    pub fn path(&self, file: &Dragged) -> Option<PathBuf> {
        file.own.clone().or_else(|| {
            self.paths
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&(file.entry.clone(), file.name.clone()))
                .cloned()
        })
    }

    /// Why each copy that failed did, taken once.
    pub fn take_failures(&self) -> Vec<String> {
        std::mem::take(&mut *self.failed.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Open an `app:/` file through the session's pinned roots and `fs.read` grants (LLP 1094.000 D3).
fn open_app(entry: &str, app: Option<&AppFiles>) -> Result<std::fs::File, String> {
    let app = app.ok_or_else(|| "the app's files are not open".to_string())?;
    app.open_file(entry)
}

/// The source of `file`'s bytes: an `app:/` file through the session's pinned
/// roots and `fs.read` grants (D3), or a shipped one.
pub(super) fn read(
    file: &Dragged,
    assets: &Assets,
    app: Option<&AppFiles>,
) -> Result<Vec<u8>, String> {
    if file.entry.starts_with("app:/") {
        let mut source = open_app(&file.entry, app)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut source, &mut bytes).map_err(|e| e.to_string())?;
        return Ok(bytes);
    }
    if let Some(path) = assets.path(&file.entry) {
        return std::fs::read(path).map_err(|e| e.to_string());
    }
    assets
        .read_asset(&file.entry)?
        .map(|bytes| bytes.to_vec())
        .ok_or_else(|| "the app does not ship it".into())
}

/// An `app:/` file's own path, as the session's pinned roots open it
/// (`GetFinalPathNameByHandleW`), for a read-only stream that reads it in place.
pub(super) fn app_path(file: &Dragged, app: Option<&AppFiles>) -> Option<PathBuf> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    if !file.entry.starts_with("app:/") {
        return None;
    }
    let opened = open_app(&file.entry, app).ok()?;
    let mut wide = vec![0u16; 1024];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            opened.as_raw_handle(),
            wide.as_mut_ptr(),
            wide.len() as u32,
            0,
        )
    };
    let length = usize::try_from(length)
        .ok()
        .filter(|n| *n > 0 && *n < wide.len())?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(
        &wide[..length],
    )))
}

/// The size of `file`'s bytes, as its stream's descriptor gives it.
pub(super) fn size(file: &Dragged, assets: &Assets, app: Option<&AppFiles>) -> u64 {
    let path = match file.entry.starts_with("app:/") {
        true => open_app(&file.entry, app)
            .ok()
            .and_then(|f| f.metadata().ok())
            .map(|m| m.len()),
        false => assets
            .path(&file.entry)
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len()),
    };
    path.or_else(|| {
        assets
            .read_asset(&file.entry)
            .ok()
            .flatten()
            .map(|b| b.len() as u64)
    })
    .unwrap_or(0)
}

/// `file` copied into `inner` under the name it is offered under, made new.
fn copy_one(
    inner: &Path,
    file: &Dragged,
    assets: &Assets,
    app: Option<&AppFiles>,
) -> Result<PathBuf, String> {
    if exact_grants::WindowsPath::validate_component(&file.name).is_err() {
        return Err("its name is no file's name".into());
    }
    std::fs::create_dir_all(inner).map_err(|e| e.to_string())?;
    let target = inner.join(&file.name);
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| e.to_string())?;
    let copied = if file.entry.starts_with("app:/") {
        open_app(&file.entry, app).and_then(|mut source| {
            std::io::copy(&mut source, &mut out)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    } else {
        read(file, assets, app).and_then(|bytes| {
            std::io::Write::write_all(&mut out, &bytes).map_err(|e| e.to_string())
        })
    };
    if copied.is_err() {
        drop(out);
        let _ = std::fs::remove_file(&target);
    }
    copied.map(|()| target)
}

/// A new folder for this drag's copies, under the system's temporary
/// folder, the folders of drags more than a day old swept first.
fn folder() -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir().join("exact-drag");
    if let Ok(old) = std::fs::read_dir(&base) {
        let stale = SystemTime::now() - Duration::from_secs(24 * 60 * 60);
        for entry in old.flatten() {
            let modified = entry.metadata().and_then(|m| m.modified());
            if modified.is_ok_and(|m| m < stale) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let at = base.join(format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&at)?;
    Ok(at)
}
