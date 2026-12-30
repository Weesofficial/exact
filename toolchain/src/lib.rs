//! Local toolchain archive and verified cache (LLP 1172.025 A1).
pub use exact_toolchain_api::*;
#[cfg(unix)]
mod app_exchange;
mod cache;
#[cfg(unix)]
mod cache_update;
pub mod catalog;
mod fetch;
pub mod http;
pub mod local;
mod parts;
pub mod payload;
#[cfg(test)]
mod payload_tests;
pub mod release;
#[cfg(unix)]
pub mod trust_bridge;
#[cfg(unix)]
pub mod trust_publish;
#[cfg(unix)]
mod trust_publish_install;
#[cfg(unix)]
mod trust_publish_origin;
mod trust_state;
mod update;
use flate2::{read::MultiGzDecoder, Compression, GzBuilder};
pub use parts::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};
#[cfg(unix)]
pub use update::hold;
pub use update::{
    update, update_core_in_cache, update_core_in_cache_with_airgap, update_in_cache,
    update_in_cache_with_airgap, Status, Update,
};

const LIMIT: u64 = 512 * 1024 * 1024;
type Files = BTreeMap<String, (Vec<u8>, bool)>;
fn refuse(code: &'static str, reason: impl ToString) -> Refusal {
    Refusal::new(code, reason)
}
fn io(e: impl ToString) -> Refusal {
    refuse("toolchain.io", e)
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':', '\0'])
        && name
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}
fn archive_name(root: &Path, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root).map_err(io)?;
    let name = relative
        .to_str()
        .ok_or_else(|| refuse("toolchain.unsafe-path", "use UTF-8 paths"))?;
    let name = name.replace(std::path::MAIN_SEPARATOR, "/");
    if !safe(&name) {
        return Err(refuse("toolchain.unsafe-path", name));
    }
    Ok(name)
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn archive_executable(path: &Path, metadata: &fs::Metadata, target: &str) -> bool {
    if Target::windows(target) {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    } else {
        macho::executable_bit(metadata)
    }
}

fn walk(root: &Path, dir: &Path, files: &mut Files, target: &str) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        let meta = fs::symlink_metadata(&path).map_err(io)?;
        let name = archive_name(root, &path)?;
        if is_link(&meta) {
            return Err(refuse("toolchain.unsafe-path", name));
        }
        if meta.is_dir() {
            walk(root, &path, files, target)?;
            continue;
        }
        if !meta.is_file() || name == "manifest.json" || name == ".complete.json" {
            return Err(refuse("toolchain.unsafe-path", name));
        }
        let executable = archive_executable(&path, &meta, target);
        files.insert(name, (fs::read(path).map_err(io)?, executable));
    }
    Ok(())
}
fn compress_archive(raw: &[u8], limit: u64) -> Result<Vec<u8>> {
    let check = |kind: &str, size: usize| {
        if size as u64 > limit {
            return Err(refuse(
                "toolchain.archive-size",
                format!(
                    "{kind} is {size} bytes. Reduce the component to fit the {limit}-byte limit"
                ),
            ));
        }
        Ok(())
    };
    check("tar archive", raw.len())?;
    let bytes = gzip(raw)?;
    check("gzip archive", bytes.len())?;
    Ok(bytes)
}

fn gz_builder() -> GzBuilder {
    GzBuilder::new().mtime(0).operating_system(255)
}
fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut g = gz_builder().write(Vec::new(), Compression::best());
    g.write_all(bytes).map_err(io)?;
    g.finish().map_err(io)
}
fn append(tar: &mut tar::Builder<Vec<u8>>, name: &str, bytes: &[u8], exec: bool) -> Result<()> {
    let mut h = tar::Header::new_ustar();
    h.set_size(bytes.len() as u64);
    h.set_mode(if exec { 0o755 } else { 0o644 });
    h.set_uid(0);
    h.set_gid(0);
    h.set_mtime(0);
    h.set_cksum();
    tar.append_data(&mut h, name, bytes).map_err(io)
}
pub fn pack(p: &Pack) -> Result<Packed> {
    pack_component(p, Component::Core, BTreeMap::new())
}
pub fn pack_component(
    p: &Pack,
    component: Component,
    parts: BTreeMap<String, Part>,
) -> Result<Packed> {
    let strict_host = matches!(
        component,
        Component::AndroidHost | Component::IosHost | Component::IosDevHost | Component::IosSimHost
    );
    pack_component_inner(p, component, parts, strict_host)
}

/// Like [`pack_component`], enforcing strict binary ABI verification on host executables
/// as well as mobile payloads (`LLP 1214.002` D3).
pub fn pack_component_verified(
    p: &Pack,
    component: Component,
    parts: BTreeMap<String, Part>,
) -> Result<Packed> {
    pack_component_inner(p, component, parts, true)
}

fn pack_component_inner(
    p: &Pack,
    component: Component,
    parts: BTreeMap<String, Part>,
    strict_host: bool,
) -> Result<Packed> {
    component.validate_pack_target(&p.target)?;
    #[cfg(windows)]
    if !Target::windows(&p.target) && p.target != "any" {
        return Err(refuse(
            "toolchain.unsupported-host",
            "pack on Unix to preserve the target's executable permissions",
        ));
    }
    if !hex(&p.commit, 40) {
        return Err(refuse("toolchain.manifest-mismatch", "use a full commit"));
    }
    let mut files = Files::new();
    walk(&p.directory, &p.directory, &mut files, &p.target)?;
    payload::verify_directory(component, &p.directory, &p.target, strict_host)?;
    if files.keys().any(|name| name.starts_with("bin/exact-")) {
        return Err(refuse(
            "toolchain.extra-executable",
            format!(
                "pack only {} and use its session and static-web modes",
                component_entry(Component::Core, &p.target)
            ),
        ));
    }
    if !files.contains_key(component_entry(component, &p.target)) {
        return Err(refuse(
            "toolchain.manifest-mismatch",
            "the component entry point is required",
        ));
    }
    let manifest = Manifest {
        version: 2,
        component,
        parts,
        commit: p.commit.clone(),
        target: p.target.clone(),
        files: files
            .iter()
            .map(|(n, (b, x))| {
                (
                    n.clone(),
                    File {
                        sha256: digest(b),
                        bytes: b.len() as u64,
                        executable: *x,
                    },
                )
            })
            .collect(),
    };
    validate_manifest_structure(&manifest)?;
    let mut sizes = BTreeMap::new();
    let manifest_bytes = serde_json::to_vec(&manifest).map_err(io)?;
    files.insert("manifest.json".into(), (manifest_bytes, false));
    let cap: usize = files
        .values()
        .map(|(b, _)| 512 + b.len().next_multiple_of(512))
        .sum();
    let mut tar = tar::Builder::new(Vec::with_capacity(cap + 1024));
    for (name, (bytes, exec)) in files {
        let mut gz = gz_builder().read(&bytes[..], Compression::best());
        let compressed = std::io::copy(&mut gz, &mut std::io::sink()).map_err(io)?;
        sizes.insert(name.clone(), (bytes.len() as u64, compressed));
        append(&mut tar, &name, &bytes, exec)?;
    }
    let raw = tar.into_inner().map_err(io)?;
    let bytes = compress_archive(&raw, LIMIT)?;
    let hash = digest(&bytes);
    fs::create_dir_all(&p.origin).map_err(io)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(&format!(".{hash}.tar.gz.tmp-"))
        .tempfile_in(&p.origin)
        .map_err(io)?;
    tmp.write_all(&bytes).map_err(io)?;
    tmp.as_file().sync_all().map_err(io)?;
    tmp.persist(p.origin.join(format!("{hash}.tar.gz")))
        .map_err(|e| io(e.error))?;
    Ok(Packed {
        hash,
        raw_bytes: raw.len() as u64,
        archive_bytes: bytes.len() as u64,
        files: sizes,
    })
}
fn unpack(bytes: &[u8], expected: &str, target: &str) -> Result<(Manifest, Files)> {
    if digest(bytes) != expected {
        return Err(refuse(
            "toolchain.hash-mismatch",
            "archive bytes differ from app.json",
        ));
    }
    let mut raw = Vec::with_capacity(bytes.len().saturating_mul(2).min(LIMIT as usize));
    MultiGzDecoder::new(bytes)
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|e| refuse("toolchain.archive-truncated", e))?;
    if raw.len() as u64 > LIMIT
        || raw.len() < 1024
        || raw.len() % 512 != 0
        || raw[raw.len() - 1024..].iter().any(|b| *b != 0)
    {
        return Err(refuse(
            "toolchain.archive-truncated",
            "expected a complete bounded tar archive",
        ));
    }
    let mismatch = |m: &str| refuse("toolchain.manifest-mismatch", m);
    let mut tar = tar::Archive::new(&raw[..]);
    let mut files = Files::new();
    for entry in tar
        .entries()
        .map_err(|e| refuse("toolchain.archive-truncated", e))?
    {
        let mut entry = entry.map_err(|e| refuse("toolchain.archive-truncated", e))?;
        let name = String::from_utf8(entry.path_bytes().to_vec())
            .map_err(|e| refuse("toolchain.unsafe-path", e))?;
        if !safe(&name) || !entry.header().entry_type().is_file() {
            return Err(refuse("toolchain.unsafe-path", name));
        }
        let mode = entry.header().mode().map_err(io)?;
        if ![0o644, 0o755].contains(&mode) {
            return Err(mismatch("unexpected mode"));
        }
        let mut content = Vec::with_capacity(entry.size().min(raw.len() as u64) as usize);
        entry.read_to_end(&mut content).map_err(io)?;
        if files.len() >= 4096 || files.insert(name, (content, mode == 0o755)).is_some() {
            return Err(mismatch("duplicate or excess entry"));
        }
    }
    drop(raw);
    // The archive's own manifest bytes stay among the files: an entry holds them as they are.
    let (manifest, _) = files
        .remove_entry("manifest.json")
        .map(|(_, listed)| listed)
        .ok_or_else(|| mismatch("missing manifest"))?;
    let m: Manifest =
        serde_json::from_slice(&manifest).map_err(|e| refuse("toolchain.manifest-mismatch", e))?;
    validate_manifest(&m, target)?;
    files.insert("manifest.json".into(), (manifest, false));
    if m.files.len() + 1 != files.len() {
        return Err(mismatch("version, commit, target or file set differs"));
    }
    for (name, file) in &m.files {
        let (b, x) = files.get(name).ok_or_else(|| mismatch(name))?;
        if !safe(name)
            || name == ".complete.json"
            || file.bytes != b.len() as u64
            || file.sha256 != digest(b)
            || file.executable != *x
        {
            return Err(mismatch(name));
        }
    }
    Ok((m, files))
}
/// The entry shipped by an archive for its declared target.
pub fn component_entry(component: Component, target: &str) -> &'static str {
    let windows = Target::windows(target);
    match component {
        Component::Core if windows => "bin/exact.exe",
        Component::Javascript if windows => "bin/bun.exe",
        Component::ManagedRust if windows => "rust/bin/rustc.exe",
        Component::Core => "bin/exact",
        Component::Javascript => "bin/bun",
        Component::Typescript if windows => "lib/tsc.exe",
        Component::Typescript => "lib/tsc",
        Component::Browser => "session/web/helper.mjs",
        Component::WebMotion => "motion.wasm",
        Component::WebBake if windows => "libexec/exact-web-bake.exe",
        Component::WebBake => "libexec/exact-web-bake",
        Component::IosHost | Component::IosDevHost | Component::IosSimHost => "apple/manifest.json",
        Component::AndroidHost => "android/manifest.json",
        Component::AndroidBuilder if windows => "dex/classes.dex",
        Component::AndroidBuilder => "android/hybrid/build.sh",
        Component::MacosHost => "macos/index.json",
        Component::GameEngine => "game/manifest.json",
        Component::ManagedRust => "rust/bin/rustc",
        Component::DebugSymbols => "symbols/manifest.json",
    }
}
fn typescript_commands(target: &str) -> [&'static str; 2] {
    let bundler = if Target::windows(target) {
        "bin/esbuild.exe"
    } else {
        "bin/esbuild"
    };
    [component_entry(Component::Typescript, target), bundler]
}
fn optional_part(name: &str) -> Option<Component> {
    Component::from_part_name(name).filter(|part| *part != Component::Core)
}

fn validate_windows_files(m: &Manifest) -> Result<()> {
    use std::collections::BTreeSet;
    let mut files = BTreeSet::from(["MANIFEST.JSON".to_owned(), ".COMPLETE.JSON".to_owned()]);
    for name in m.files.keys() {
        let key = name.to_uppercase();
        if name
            .split('/')
            .any(|part| exact_grants::WindowsPath::validate_component(part).is_err())
            || key.starts_with("BIN/EXACT-")
            || !files.insert(key)
        {
            return Err(refuse("toolchain.unsafe-path", name));
        }
    }
    for key in &files {
        if key
            .match_indices('/')
            .any(|(i, _)| files.contains(&key[..i]))
        {
            return Err(refuse("toolchain.unsafe-path", key));
        }
    }
    Ok(())
}

fn validate_manifest_structure(m: &Manifest) -> Result<()> {
    m.component.validate_pack_target(&m.target)?;
    if Target::windows(&m.target) || cfg!(windows) {
        validate_windows_files(m)?;
    }
    if m.version != 2
        || !hex(&m.commit, 40)
        || !m
            .files
            .contains_key(component_entry(m.component, &m.target))
        || (m.component == Component::WebBake
            && !m
                .files
                .contains_key("lib/wasm32-unknown-unknown/libexact_plan.rlib"))
        || (m.component == Component::Typescript
            && (!typescript_commands(&m.target)
                .iter()
                .all(|&name| m.files.get(name).is_some_and(|file| file.executable))
                || !m.files.contains_key("lib/lib.es2020.d.ts")
                || !m.files.contains_key("lib/lib.dom.d.ts")))
        || m.files.keys().any(|p| p.starts_with("bin/exact-"))
        || (m.component != Component::Core && !m.parts.is_empty())
        || m.parts.iter().any(|(name, part)| {
            optional_part(name).is_none()
                || !hex(&part.sha256, 64)
                || part.archive_bytes == 0
                || part.archive_bytes > LIMIT
        })
    {
        return Err(refuse(
            "toolchain.manifest-mismatch",
            "invalid component, file set or part pin",
        ));
    }
    Ok(())
}
fn validate_manifest(m: &Manifest, target: &str) -> Result<()> {
    m.component.accepts_host_target(&m.target, target)?;
    validate_manifest_structure(m)
}
pub fn manifest(root: &Path) -> Result<Manifest> {
    manifest_for(root, TARGET)
}
fn manifest_for(root: &Path, target: &str) -> Result<Manifest> {
    let m: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json")).map_err(io)?)
        .map_err(|e| refuse("toolchain.manifest-mismatch", e))?;
    validate_manifest(&m, target)?;
    Ok(m)
}
/// A complete entry whose app recorded this origin and this cache is returned from the
/// cache, and nothing names the origin. Any other launch keeps the origin, the cache and
/// the app apart in full first, and the app then keeps the record; the paths that
/// separation resolved are the ones an archive is read from, installed in and returned
/// under. Every caller names its app.
pub fn install(f: &Fetch, app: &Path) -> Result<Installed> {
    install_pinned(f, app, false, false)
}

pub fn install_pinned(f: &Fetch, app: &Path, verify: bool, airgapped: bool) -> Result<Installed> {
    install_as(f, app, verify, LAUNCH, None, &mut None, airgapped)
}
const LAUNCH: &str = "launch again with the origin reachable, which fetches both";
const OPEN: &str = "open the app on the web host with the origin reachable, which fetches both";
/// A cache refusal names the entry and carries its remedy. Refetching is the fallback.
pub(crate) fn of_entry(entry: &Path, again: &str, e: Refusal) -> Refusal {
    let refetch = || format!("remove this cache entry and its archive and {again}");
    Refusal {
        reason: format!("in {}: {}", entry.display(), e.reason),
        remedy: Some(e.remedy.unwrap_or_else(refetch)),
        ..e
    }
}
/// Every path that meets a marker admits its entry here: by the marker, or else by the
/// bytes, and an entry found as pinned is then given a marker of its own files. `verify`
/// compares the bytes whatever the marker says, once. `held` says the caller has the
/// cache lock. Each refusal names the entry and the action that clears it.
pub(crate) fn admit(
    entry: &Path,
    hash: &str,
    target: &str,
    held: bool,
    verify: bool,
    again: &str,
) -> Result<()> {
    if let Some(complete) = check_entry(entry, hash, target, verify, again)? {
        let _ = cache::restamp(entry, complete, held, false);
    }
    Ok(())
}

pub(crate) fn check_entry(
    entry: &Path,
    hash: &str,
    target: &str,
    verify: bool,
    again: &str,
) -> Result<Option<cache::Complete>> {
    let named = |e| of_entry(entry, again, e);
    if verify | !cache::fast(entry, hash).map_err(named)? {
        return settle(entry, hash, target, verify).map(Some).map_err(named);
    }
    manifest_for(entry, target).map_err(named)?;
    Ok(None)
}
fn install_as(
    f: &Fetch,
    app: &Path,
    verify: bool,
    again: &str,
    size: Option<u64>,
    deadline: &mut Option<fetch::Deadline>,
    airgapped: bool,
) -> Result<Installed> {
    if !hex(&f.hash, 64) {
        return Err(refuse(
            "toolchain.pin-invalid",
            "expected sha256: followed by 64 lowercase hex digits",
        ));
    }
    let (found, _) = local::resolve_cache(&f.cache)?;
    let directory = found.join(&f.hash);
    if directory.try_exists().map_err(io)? {
        let needs_record = !local::checked(&f.origin, &found, app);
        if needs_record {
            install_places(f, &found, app, true, deadline)?;
        }
        admit(&directory, &f.hash, &f.target, false, verify, again)?;
        if needs_record {
            local::keep(&f.origin, &found, app);
        }
        return Ok(Installed {
            directory,
            fetched_bytes: 0,
        });
    }
    #[cfg(unix)]
    hold("cache");
    let [origin, cache] = install_places(f, &found, app, false, deadline)?;
    let source = fetch::Origin::open(
        &origin,
        "toolchain.origin-invalid",
        deadline.expect("a fetch has a deadline"),
        airgapped,
    )?;
    let bytes = source.archive(&f.hash, size)?;
    let name = release::blob_path(&f.hash);
    let (_, files) = unpack(&bytes, &f.hash, &f.target).map_err(|e| Refusal {
        reason: format!("{}: {}", name.display(), e.reason),
        ..e
    })?;
    fs::create_dir_all(&cache).map_err(io)?;
    let directory = cache.join(&f.hash);
    let archive = cache.join(name);
    let _lock = cache::lock(&cache)?;
    cache::sweep(&cache)?;
    let stage = cache::stage(&cache, &f.hash)?;
    let result = (|| {
        cache::write_tree(&stage, &f.hash, bytes.len() as u64, files)?;
        let temp_archive = stage.join(".archive");
        cache::write_private(&temp_archive, &bytes)?;
        fs::rename(temp_archive, archive).map_err(io)?;
        // The loser of a race settles the entry the winner published, never a stage.
        if !cache::publish(&stage, &directory)? || verify {
            admit(&directory, &f.hash, &f.target, true, verify, again)?;
        }
        Ok(())
    })();
    // Until its rename succeeds the stage is this attempt's; after it, the name may be another's.
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result?;
    local::keep(&f.origin, &cache, app);
    Ok(Installed {
        directory,
        fetched_bytes: bytes.len() as u64,
    })
}

fn install_places(
    f: &Fetch,
    found: &Path,
    app: &Path,
    warm: bool,
    deadline: &mut Option<fetch::Deadline>,
) -> Result<[std::path::PathBuf; 2]> {
    if deadline.is_none() {
        *deadline = Some(fetch::Deadline::new()?);
    }
    if local::located(&f.origin) {
        return local::apart(&f.origin, [&f.cache, found], app, warm);
    }
    let (origin, cache, found, app) = (
        f.origin.clone(),
        f.cache.clone(),
        found.to_owned(),
        app.to_owned(),
    );
    deadline
        .expect("separation has a deadline")
        .run("origin directory", move || {
            local::apart(&origin, [&cache, &found], &app, warm)
        })
}
pub fn pin(app: &Path) -> Result<String> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&local::read_app(&app.join("app.json"))?.0).map_err(io)?;
    pin_from(&manifest)
}
fn pin_from(manifest: &serde_json::Value) -> Result<String> {
    let hash = manifest
        .get("toolchain")
        .and_then(|v| v.as_str())
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|h| hex(h, 64))
        .ok_or_else(|| {
            refuse(
                "toolchain.pin-invalid",
                "set app.json toolchain to sha256:<hash>",
            )
        })?;
    Ok(hash.to_string())
}

/// Full archive and payload hashing is an explicit operation, and what settles an entry
/// whose metadata is not as its marker has it.
pub fn verify(f: &Fetch, app: &Path) -> Result<Installed> {
    install_pinned(f, app, true, false)
}
/// As `verify`, for an optional part: a launch fetches none, the command that uses it does.
pub fn verify_part(f: &Fetch, app: &Path) -> Result<Installed> {
    install_as(f, app, true, OPEN, None, &mut None, false)
}
/// The entry against the archive kept beside it, whose own hash is the pin: the file set,
/// then every byte, the manifest's as any other file's. Returns the archive's size. Nothing
/// here names an origin; each refusal names the file and what clears it.
fn settle(directory: &Path, hash: &str, target: &str, verify: bool) -> Result<cache::Complete> {
    let kept = directory.with_extension("tar.gz");
    let bytes = match fs::read(&kept) {
        Ok(bytes) => bytes,
        Err(error) => {
            if !verify && error.kind() == std::io::ErrorKind::NotFound {
                if let Some(complete) = cache::without_archive(directory, hash, target)? {
                    return Ok(complete);
                }
            }
            return Err(cache::unread(&kept, error));
        }
    };
    let (pinned, files) = unpack(&bytes, hash, target).map_err(|e| {
        let what = format!("is not the pinned archive ({})", e.reason);
        Refusal {
            reason: cache::differs(&kept.to_string_lossy(), &what).reason,
            ..e
        }
    })?;
    let manifest_sha256 = digest(&files["manifest.json"].0);
    let stamps = cache::check_manifest(directory, &pinned)?;
    let mut buf = [0u8; 64 * 1024];
    for (name, (expected, _)) in files {
        release::observe("hash", "installed", expected.len());
        let unread = |e| cache::unread(name.as_ref(), e);
        let file = fs::File::open(directory.join(&name)).map_err(unread)?;
        if !matches_bytes(file, &expected, &mut buf).map_err(unread)? {
            return Err(cache::differs(&name, "differs in bytes"));
        }
    }
    Ok(cache::Complete::verified(
        hash,
        bytes.len() as u64,
        manifest_sha256,
        stamps,
    ))
}

fn matches_bytes(mut file: impl Read, expected: &[u8], buf: &mut [u8]) -> std::io::Result<bool> {
    let mut rest = Some(expected);
    loop {
        // A read error takes precedence even if an earlier chunk differed.
        match file.read(buf) {
            Ok(0) => return Ok(rest == Some(&[])),
            Ok(n) => rest = rest.and_then(|bytes| bytes.strip_prefix(&buf[..n])),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}
