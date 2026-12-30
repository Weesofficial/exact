//! Completion is published last; warm admission reads metadata, never payload bytes, unless
//! the metadata disagrees: then the bytes settle it (`crate::install`).
use crate::{digest, io, refuse, release, Files, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};
#[cfg(unix)]
use std::{
    fs::{DirBuilder, OpenOptions, Permissions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
};
#[cfg(windows)]
#[path = "cache_windows.rs"]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{create_private_dir, lock_existing, write_private};
#[cfg(windows)]
use windows::{read_marker, stamps, write_files};

pub fn lock(cache: &Path) -> Result<File> {
    lock_existing(cache)?.ok_or_else(|| io("the cache directory disappeared"))
}

#[cfg(unix)]
pub(crate) fn lock_existing(cache: &Path) -> Result<Option<File>> {
    use rustix::fs::{openat, Mode, OFlags, CWD};
    let lock = match openat(
        CWD,
        cache,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(error) => return Err(io(error)),
    };
    lock.lock().map_err(io)?;
    Ok(Some(lock))
}

#[cfg(unix)]
fn private_dir() -> DirBuilder {
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder
}

#[cfg(unix)]
pub(crate) fn create_private_dir(path: &Path) -> std::io::Result<()> {
    private_dir().create(path)
}

#[cfg(unix)]
fn write_mode(path: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(io)?;
    f.write_all(bytes).map_err(io)?;
    if let Some(m) = mode {
        f.set_permissions(Permissions::from_mode(m)).map_err(io)?;
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    write_mode(path, bytes, None)
}

#[cfg(unix)]
fn write_files(root: &Path, files: Files) -> Result<()> {
    // Every mode is set, the manifest's too, so none is left to the umask.
    let mut last_dir = None;
    for (name, (content, exec)) in files {
        let path = root.join(name);
        let parent = path.parent().expect("a payload has a parent");
        if last_dir.as_deref() != Some(parent) {
            private_dir().recursive(true).create(parent).map_err(io)?;
            last_dir = Some(parent.to_path_buf());
        }
        write_mode(&path, &content, Some(if exec { 0o755 } else { 0o644 }))?;
    }
    Ok(())
}

pub fn write_tree(root: &Path, hash: &str, archive_bytes: u64, files: Files) -> Result<()> {
    let manifest_sha256 = digest(&files["manifest.json"].0);
    write_files(root, files)?;
    let mut stamps_by_name = BTreeMap::new();
    stamps(root, root, &mut stamps_by_name)?;
    let marker = Complete::verified(hash, archive_bytes, manifest_sha256, stamps_by_name);
    write_private(
        &root.join(".complete.json"),
        &serde_json::to_vec(&marker).map_err(io)?,
    )
}

/// A file as its installer saw it, with timestamps at filesystem resolution.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Stamp {
    bytes: u64,
    mode: u32,
    modified: (i64, i64),
    changed: (i64, i64),
    device: u64,
    inode: u64,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Complete {
    hash: String,
    archive_bytes: u64,
    files: BTreeMap<String, Stamp>,
    #[serde(default)]
    manifest_sha256: Option<String>,
}

impl Complete {
    pub(crate) fn verified(
        hash: &str,
        archive_bytes: u64,
        manifest_sha256: String,
        files: BTreeMap<String, Stamp>,
    ) -> Self {
        Self {
            hash: hash.into(),
            archive_bytes,
            files,
            manifest_sha256: Some(manifest_sha256),
        }
    }
}
#[cfg(unix)]
fn stamps(root: &Path, dir: &Path, files: &mut BTreeMap<String, Stamp>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| unread(dir, e))? {
        let entry = entry.map_err(|e| unread(dir, e))?;
        if dir == root && entry.file_name() == ".complete.json" {
            continue;
        }
        let path = entry.path();
        let m = fs::symlink_metadata(&path).map_err(|e| unread(&path, e))?;
        if m.is_dir() {
            stamps(root, &path, files)?;
            continue;
        }
        let name = path
            .strip_prefix(root)
            .map_err(io)?
            .to_str()
            .ok_or_else(|| io("non-UTF-8 cache path"))?
            .to_string();
        if !m.is_file() {
            return Err(differs(&name, "is a link or special file"));
        }
        files.insert(
            name,
            Stamp {
                bytes: m.len(),
                mode: m.mode(),
                modified: (m.mtime(), m.mtime_nsec()),
                changed: (m.ctime(), m.ctime_nsec()),
                device: m.dev(),
                inode: m.ino(),
            },
        );
    }
    Ok(())
}
/// A refusal that names the file and what differed; `crate::admit` names the entry and the
/// remedy.
pub fn differs(name: &str, what: &str) -> crate::Refusal {
    refuse("toolchain.manifest-mismatch", format!("{name} {what}"))
}
pub fn unread(path: &Path, e: impl ToString) -> crate::Refusal {
    let what = format!("cannot be read ({})", e.to_string());
    differs(&path.to_string_lossy(), &what)
}
/// Refuses the first name the entry holds and its pin lacks, or else the first it lacks.
fn names<A, B>(held: &BTreeMap<String, A>, pinned: &BTreeMap<String, B>) -> Result<()> {
    let extra = held.keys().find(|n| !pinned.contains_key(*n));
    let absent = pinned.keys().find(|n| !held.contains_key(*n));
    let first = extra.map(|n| (n, "is extra"));
    let first = first.or(absent.map(|n| (n, "is absent")));
    first.map_or(Ok(()), |(name, what)| Err(differs(name, what)))
}
/// A copy whose bytes were found as pinned is given a marker of its own files: written in a
/// stage and renamed into the entry, under the cache lock: the caller's where it is `held`,
/// since a second opening of the lock would wait on the first. A caller whose cache cannot
/// be written ignores the failure, and the entry is hashed again at its next launch. A
/// marker that is already the one to write is left, and then no lock is taken.
pub fn restamp(root: &Path, complete: Complete, held: bool, durable: bool) -> Result<()> {
    let (cache, at) = (
        root.parent().expect("in a cache"),
        root.join(".complete.json"),
    );
    let marker = serde_json::to_vec(&complete).map_err(io)?;
    if fs::read(&at).is_ok_and(|written| written == marker) {
        return Ok(());
    }
    let _lock = (!held).then(|| lock(cache)).transpose()?;
    let stage = stage(cache, &complete.hash)?;
    let from = stage.join(".complete.json");
    let moved = (|| {
        write_private(&from, &marker)?;
        if durable {
            File::open(&from).and_then(|f| f.sync_all()).map_err(io)?;
        }
        fs::rename(from, at).map_err(io)?;
        if durable {
            File::open(root).and_then(|f| f.sync_all()).map_err(io)?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(stage);
    moved
}
/// The fast path: whether the marker is of this pin and every file is as the marker has it.
/// A marker that is no regular file, a link or special file, and a name the marker lacks or
/// the entry lacks are refused here, before anything is hashed. A marker that does not parse
/// (one cut short by a power loss) disagrees, and the bytes settle it.
#[cfg(unix)]
fn read_marker(root: &Path) -> Result<Option<Complete>> {
    let at = root.join(".complete.json");
    let regular = |m: fs::Metadata| m.is_file() && m.len() < 8 * 1024 * 1024;
    let entry = fs::symlink_metadata(root).is_ok_and(|m| m.is_dir());
    let whole = entry && fs::symlink_metadata(&at).is_ok_and(regular);
    let bytes = whole.then(|| fs::read(at).ok()).flatten().ok_or_else(|| {
        let marker = ".complete.json is not a regular file that can be read";
        let what = [ENTRY, marker][entry as usize];
        refuse("toolchain.incomplete-cache", what)
    })?;
    Ok(serde_json::from_slice(&bytes).ok())
}

pub fn fast(root: &Path, hash: &str) -> Result<bool> {
    let Some(marker) = read_marker(root)? else {
        return Ok(false);
    };
    let mut files = BTreeMap::new();
    stamps(root, root, &mut files)?;
    names(&files, &marker.files)?;
    let kept = |s: &Stamp| {
        let exec = s.mode & 0o111 != 0;
        (s.bytes, exec, s.modified, s.changed, s.device, s.inode)
    };
    Ok(marker.hash == hash && marker.files.values().map(kept).eq(files.values().map(kept)))
}

const ENTRY: &str = "the entry is not a directory (it is a link, a file or absent)";
/// The archive size a marker records. A marker that does not parse here is one the admission
/// settled and could not rewrite (the cache cannot be written), which the caller names.
pub fn archive_bytes(root: &Path) -> Result<u64> {
    let what = ".complete.json does not parse and this cache could not be written to replace it";
    let read = fs::read(root.join(".complete.json")).map_err(io)?;
    let m: Complete =
        serde_json::from_slice(&read).map_err(|_| refuse("toolchain.incomplete-cache", what))?;
    Ok(m.archive_bytes)
}

pub(crate) fn check_manifest(
    root: &Path,
    manifest: &crate::Manifest,
) -> Result<BTreeMap<String, Stamp>> {
    let mut files = BTreeMap::new();
    stamps(root, root, &mut files)?;
    listed(files, manifest)
}

/// Stamps taken before any byte is compared, checked against the manifest's names, sizes and
/// executable bits.
fn listed(
    mut files: BTreeMap<String, Stamp>,
    manifest: &crate::Manifest,
) -> Result<BTreeMap<String, Stamp>> {
    let listed = files
        .remove("manifest.json")
        .ok_or_else(|| differs("manifest.json", "is absent"))?;
    if listed.mode & 0o111 != 0 {
        return Err(differs("manifest.json", "differs in mode"));
    }
    names(&files, &manifest.files)?;
    let check_mode = cfg!(unix) || crate::Target::windows(&manifest.target);
    for (name, expected) in &manifest.files {
        if files[name].bytes != expected.bytes {
            return Err(differs(name, "differs in size"));
        }
        if check_mode && (files[name].mode & 0o111 != 0) != expected.executable {
            return Err(differs(name, "differs in mode"));
        }
    }
    files.insert("manifest.json".into(), listed);
    Ok(files)
}

pub(crate) fn without_archive(root: &Path, hash: &str, target: &str) -> Result<Option<Complete>> {
    let Some(complete) = read_marker(root)?.filter(|m| m.hash == hash) else {
        return Ok(None);
    };
    let Some(expected) = complete.manifest_sha256 else {
        return Ok(None);
    };
    let mut stamped = BTreeMap::new();
    stamps(root, root, &mut stamped)?;
    let read_entry = |name, limit| {
        let bytes = release::read(&root.join(name), limit, name, "toolchain.manifest-mismatch")?;
        release::observe("hash", "installed", bytes.len());
        Ok(bytes)
    };
    let name = "manifest.json";
    let bytes = read_entry(name, crate::LIMIT)?;
    if digest(&bytes) != expected {
        return Err(differs(name, "differs in bytes"));
    }
    let manifest = serde_json::from_slice(&bytes).map_err(|e| unread(Path::new(name), e))?;
    crate::validate_manifest(&manifest, target)?;
    let files = listed(stamped, &manifest)?;
    for (name, file) in &manifest.files {
        if digest(&read_entry(name, file.bytes)?) != file.sha256 {
            return Err(differs(name, "differs in bytes"));
        }
    }
    Ok(Some(Complete::verified(
        hash,
        complete.archive_bytes,
        expected,
        files,
    )))
}

const STAGE: &str = ".stage";
/// A stage is a fresh directory unique to the attempt: `create_dir` is exclusive, so a name
/// another thread or process holds is skipped, never shared.
pub fn stage(cache: &Path, hash: &str) -> Result<std::path::PathBuf> {
    let mut n = 0;
    loop {
        let stage = cache.join(format!(".{hash}.{}.{n}{STAGE}", std::process::id()));
        match create_private_dir(&stage) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            created => return created.map(|()| stage).map_err(io),
        }
    }
}
/// The rename publishes a complete directory at once. An installer that loses the race to
/// another installer of the same pin is told so (`false`), and admits the winner's directory.
pub fn publish(stage: &Path, directory: &Path) -> Result<bool> {
    match fs::rename(stage, directory) {
        Ok(()) => Ok(true),
        Err(_) if directory.try_exists().map_err(io)? => {
            let _ = fs::remove_dir_all(stage);
            Ok(false)
        }
        Err(e) => Err(io(e)),
    }
}
/// A crash between staging and publishing leaves a stage. A stage is written in seconds, so one
/// untouched for an hour has no writer; the next fetching install removes it.
pub fn sweep(cache: &Path) -> Result<()> {
    for entry in fs::read_dir(cache).map_err(io)? {
        let entry = entry.map_err(io)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            && name.ends_with(STAGE)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 3600))
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}
