use crate::*;
use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, io::ErrorKind::NotFound};
// The bootstrap sets this only for its explicitly authorized origin. The local
// account that launches the client controls its environment and is trusted.
pub const AIRGAPPED_ORIGIN: &str = "EXACT_TOOLCHAIN_AIRGAPPED_ORIGIN";

pub fn parts_for(usage: Use) -> &'static [&'static str] {
    match usage {
        Use::Hostless | Use::WebBuild => &[],
        Use::WebTypescript => &["typescript"],
        Use::WebMotion => &["web-motion"],
        Use::WebBake => &["managed-rust", "web-bake"],
        Use::Browser => &["javascript", "browser"],
        Use::IosDeviceStamp => &["ios-dev-host"],
        Use::IosSimStamp => &["ios-sim-host"],
        Use::AndroidBuild => &["android-builder"],
        Use::MacosBuild => &["macos-host"],
    }
}
/// Install the parts selected by a command launched from a packed core.
pub fn install_core_parts(
    root: &Path,
    core: &Manifest,
    usage: Use,
    app: &Path,
) -> Result<BTreeMap<String, Installed>> {
    let Some(cache) = root.parent() else {
        return Err(refuse(
            "toolchain.cache-invalid",
            "the installed core must be inside its cache",
        ));
    };
    let hash = root.file_name().unwrap_or_default().to_string_lossy();
    let fetch = Fetch {
        hash: hash.into_owned(),
        cache: cache.into(),
        origin: std::env::var("EXACT_TOOLCHAIN_ORIGIN").unwrap_or_default(),
        target: TARGET.into(),
    };
    install_parts(&fetch, core, usage, parts_for(usage), app)
}

pub fn install_parts(
    f: &Fetch,
    core: &Manifest,
    usage: Use,
    requested: &[&str],
    app: &Path,
) -> Result<BTreeMap<String, Installed>> {
    if requested != parts_for(usage) {
        return Err(refuse(
            "toolchain.unused-part",
            "fetch only the parts required by this operation",
        ));
    }
    validate_manifest(core, &f.target)?;
    if core.component != Component::Core {
        return Err(refuse(
            "toolchain.manifest-mismatch",
            "parts must be pinned by the core manifest",
        ));
    }
    // Admit the whole requested set before contacting the origin.
    for &name in requested {
        if !core.parts.contains_key(name) {
            let reason = format!("{name} has no hash in the core manifest");
            return Err(refuse("toolchain.unpinned-part", reason));
        }
    }
    // The bootstrap names the app it launched for, and the caller its own where the
    // bootstrap named none, so a fetch here keeps the origin, the cache and that app apart
    // as a fetching launch does, and a complete part is taken on that app's record.
    let named = std::env::var_os("EXACT_TOOLCHAIN_APP").map(PathBuf::from);
    let app = named.as_deref().unwrap_or(app);
    let airgapped =
        std::env::var_os(AIRGAPPED_ORIGIN).is_some_and(|origin| origin == f.origin.as_str());
    // Windows has no `exact open web`. Every host has the check that fetches these tools.
    let again = match usage {
        Use::WebTypescript => "run `exact check web` with the origin reachable, which fetches both",
        _ => OPEN,
    };
    let mut installed = BTreeMap::new();
    let mut deadline = None;
    for name in requested {
        let mismatch = || {
            refuse(
                "toolchain.part-mismatch",
                format!("{name} differs from its core declaration"),
            )
        };
        let part = &core.parts[*name];
        let f = Fetch {
            hash: part.sha256.clone(),
            ..f.clone()
        };
        let started = std::time::Instant::now();
        let result = install_as(
            &f,
            app,
            false,
            again,
            Some(part.archive_bytes),
            &mut deadline,
            airgapped,
        )
        .map_err(|error| match error.code {
            "toolchain.archive-size" => mismatch(),
            _ => error,
        })?;
        let m = manifest_for(&result.directory, &f.target)?;
        let component = optional_part(name)
            .ok_or_else(|| refuse("toolchain.part-mismatch", format!("unknown part {name:?}")))?;
        if m.component != component
            || m.commit != core.commit
            || cache::archive_bytes(&result.directory)
                .map_err(|e| of_entry(&result.directory, again, e))?
                != part.archive_bytes
        {
            return Err(mismatch());
        }
        eprintln!(
            "toolchain: part={name} fetched_bytes={} elapsed_ns={}",
            result.fetched_bytes,
            started.elapsed().as_nanos()
        );
        installed.insert(name.to_string(), result);
    }
    Ok(installed)
}
/// The declared parts' directories for `PATH`, less any the cache holds incomplete: one
/// that is there without its completion marker is dropped. The marker's presence is the
/// whole test; a command that uses a part checks what its marker records. An absent part
/// stays, because the child that fetches it later runs it by name.
pub fn part_directories(f: &Fetch, core: &Manifest) -> BTreeMap<String, PathBuf> {
    core.parts
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "web-motion" | "web-bake" | "typescript"))
        .filter(|(name, _)| !Target::windows(&f.target) || *name != "android-builder")
        .map(|(name, p)| (name.clone(), f.cache.join(&p.sha256)))
        .filter(|(_, directory)| {
            let absent = std::fs::symlink_metadata(directory).is_err_and(|e| e.kind() == NotFound);
            absent || directory.join(".complete.json").is_file()
        })
        .collect()
}
