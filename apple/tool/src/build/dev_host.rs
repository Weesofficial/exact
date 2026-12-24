//! Unsigned development host packers (`dev-sim` and `dev-device`, LLP 1242 D1–D2).
use super::*;
use exact_apple_stamp::{
    host_manifest::{sha256_hex, HostPackManifest, SdkMetadata, HOST_MANIFEST_REL_PATH},
    SdkTarget,
};

pub(super) fn linked_minimum(build: &str) -> Result<String> {
    let mut versions = build.lines().filter_map(|line| {
        let (field, value) = line.trim().split_once(char::is_whitespace)?;
        (field == "minos").then(|| value.trim())
    });
    let version = versions
        .next()
        .ok_or("missing host LC_BUILD_VERSION minos")?;
    reject_if!(versions.next().is_some() => "ambiguous host LC_BUILD_VERSION minos");
    exact_apple_stamp::plist::validate_apple_version("minos", version)
        .map_err(|err| err.to_string())?;
    Ok(version.to_owned())
}

fn detect_sdk_metadata(simulator: bool, executable: &Path) -> Result<SdkMetadata> {
    let (_, platform_name, _) = catalogue::names(simulator);
    let query = |flag: &str| run("xcrun", &strings(&["--sdk", platform_name, flag]));
    let platform_version = query("--show-sdk-version")?;
    let build = query("--show-sdk-build-version")?;
    let load_commands = run(
        "xcrun",
        &strings(&["vtool", "-show-build", &executable.to_string_lossy()]),
    )?;
    let xcode_out = run("xcodebuild", &strings(&["-version"]))?;
    let mut xcode = "1600".to_string();
    let mut xcode_build = "16A242d".to_string();
    for line in xcode_out.lines() {
        if let Some(ver) = line.strip_prefix("Xcode ") {
            let parts: Vec<u32> = ver
                .trim()
                .split('.')
                .filter_map(|p| p.parse().ok())
                .collect();
            xcode = format!(
                "{:02}{}0",
                parts.first().copied().unwrap_or(16),
                parts.get(1).copied().unwrap_or(0)
            );
        } else if let Some(b) = line.strip_prefix("Build version ") {
            xcode_build = b.trim().to_string();
        }
    }
    Ok(SdkMetadata {
        name: format!("{platform_name}{platform_version}"),
        build,
        platform_name: platform_name.into(),
        platform_version,
        minimum_os_version: linked_minimum(&load_commands)?,
        xcode,
        xcode_build,
    })
}

fn validate_commit(commit: &str) -> Result<String> {
    reject_if!(commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) =>
        "invalid 40-hex commit {commit:?}");
    Ok(commit.to_ascii_lowercase())
}

fn emit_pack(
    out: &Path,
    commit: &str,
    target: SdkTarget,
    bundle: &Path,
    link_map: &Path,
) -> Result<PathBuf> {
    let commit = validate_commit(commit)?;
    let simulator = target == SdkTarget::Simulator;
    let mut manifest = HostPackManifest::default_for(target);
    let host = &mut manifest.hosts[0];
    let bundle_dst = out.join(&host.bundle_dir);
    if bundle_dst.exists() {
        fs::remove_dir_all(&bundle_dst)?;
    }
    resident::copy(bundle, &bundle_dst)?;
    if bundle_dst.join("_CodeSignature").exists() {
        fs::remove_dir_all(bundle_dst.join("_CodeSignature"))?;
    }
    // Strip placeholder per-app payloads; the stamper writes the target app's own plan,
    // development tables, and baked vectors, and `verify-payload` admits only the host
    // Mach-O binary and bundle metadata.
    for placeholder in [
        "hello.plan",
        "hello.sites",
        "hello.selections",
        "vectors.bin",
    ] {
        let p = bundle_dst.join(placeholder);
        if p.is_file() {
            fs::remove_file(&p)?;
        }
    }
    // The local simulator product is ad hoc signed. The signature is also
    // embedded in its Mach-O, independently of the bundle's signature files.
    if simulator {
        run(
            "/usr/bin/codesign",
            &[
                "--remove-signature".into(),
                bundle_dst.join(&host.executable_name).display().to_string(),
            ],
        )?;
    }
    let executable = bundle_dst.join(&host.executable_name);
    let exec_bytes = fs::read(&executable)?;
    host.host_bytes = exec_bytes.len() as u64;
    host.executable_sha256 = sha256_hex(&exec_bytes);
    let link_map = fs::read(link_map)?;
    let base_ledger = ledger::of_link_map(&link_map, host.host_bytes)?;
    let ledger_rel = format!("apple/{}/ledger.json", host.id);
    write_pretty(out.join(&ledger_rel), &base_ledger)?;
    host.ledger_path = Some(ledger_rel);
    host.symbols_id = Some(format!("exact-symbols-{}-{commit}.tar.zst", host.id));
    manifest.commit = commit;
    manifest.sdk = detect_sdk_metadata(simulator, &executable)?;
    module_pack::pack(out, &manifest, simulator)?;
    let manifest_path = out.join(HOST_MANIFEST_REL_PATH);
    write_pretty(&manifest_path, &manifest)?;
    Ok(manifest_path)
}

/// Packs an unsigned `dev-sim` (`ios-sim-host`, `PLATFORM_IOSSIMULATOR = 7`) directory
/// with `apple/manifest.json`, `apple/dev-sim/Hello.app`, and compact `ledger.json`.
pub fn pack_dev_sim(out: &Path, commit: &str) -> Result<PathBuf> {
    let prepared = prebuilt::prepare_for(prebuilt::Recipe::LIVE, |_| Ok(()))?;
    emit_pack(
        out,
        commit,
        SdkTarget::Simulator,
        &prepared.host.join("Hello.app"),
        &prepared.host.join("link.map"),
    )
}

/// Packs an unsigned `dev-device` (`ios-dev-host`, `PLATFORM_IOS = 2`) directory on
/// `engine/core` (`StyleColumn::Web`, unconditional `URLSession`, compiled without
/// `-D RESIDENT`) with `apple/manifest.json`, `apple/dev-device/Hello.app`, and `ledger.json`.
pub fn pack_dev_device(out: &Path, commit: &str) -> Result<PathBuf> {
    let product = core_product::build_dev_device()?;
    let host_dir = product
        .bundle
        .parent()
        .ok_or("dev-device bundle has no parent directory")?;
    emit_pack(
        out,
        commit,
        SdkTarget::Device,
        &product.bundle,
        &host_dir.join("link.map"),
    )
}
