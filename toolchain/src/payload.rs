//! Pure-Rust pack-time native binary ABI verification (LLP 1214.002).
#![forbid(unsafe_code)]

use crate::invalid_payload as bad;
use crate::macho::{
    self, has_native_magic, verify_slice, visit_slices, MachoPolicy, CPU_TYPE_ARM64,
};
use crate::{Component, Component::*, Refusal, Result, Target};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const PAGE_16K: u64 = 16_384;
const ANDROID_NDK_ALLOWED: &[&str] = &[
    "libc.so",
    "libm.so",
    "libdl.so",
    "liblog.so",
    "libandroid.so",
    "libvulkan.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libEGL.so",
    "libOpenSLES.so",
    "libaaudio.so",
    "libmediandk.so",
    "libjnigraphics.so",
    "libz.so",
    "libcamera2ndk.so",
    "libnativewindow.so",
];

const METADATA_EXTENSIONS: &[&str] = &[
    "json",
    "txt",
    "h",
    "modulemap",
    "swift",
    "kt",
    "java",
    "plist",
    "md",
    "js",
    "mjs",
    "wasm",
];

fn u16_le(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn u64_le(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn is_metadata_path(rel: &str) -> bool {
    let ext = Path::new(rel).extension().unwrap_or_default();
    METADATA_EXTENSIONS
        .iter()
        .any(|name| ext.eq_ignore_ascii_case(name))
}

fn is_android_so_path(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap();
    name.ends_with(".so") || name.contains(".so.")
}

const REMOVE_CODE: &str =
    "remove this entry and pack only the unsigned host executable and its resources";
const SEPARATE: &str = "give each template with its own executable its own directory";

// Layout exported by apple/tool/src/build/module_pack.rs. Host verification also
// runs on non-Apple platforms, without a Swift compiler or the Apple builder.
const IOS_MODULE_INPUTS: &[&str] = &[
    "ExactHost.o",
    "libExactSession.a",
    "libExactModules.a",
    "libExactAppModules.a",
    "libExactVectors.a",
    "libExactClipboardAdapter.a",
    "ExactModules.swiftmodule",
    "ExactAppModules.swiftmodule",
    "ExactModules.swiftinterface",
    "ExactAppModules.swiftinterface",
];

const REPACK: &str = "rebuild the complete module kit with its unsigned iOS development host";

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct AppleManifest {
    commit: String,
    target: String,
    hosts: Vec<Template>,
}

#[derive(serde::Deserialize)]
struct Template {
    bundle_dir: PathBuf,
    executable_name: PathBuf,
    executable_sha256: String,
    ledger_path: Option<PathBuf>,
}

type Claims<'a> = (Vec<&'a str>, bool);

impl AppleManifest {
    /// Reads template paths as the stamper does. It refuses an empty template list.
    fn read(bytes: &[u8], rel: &str) -> Result<Self> {
        let fix = "list each template under hosts with paths relative to the pack root";
        let mut manifest: Self = serde_json::from_slice(bytes).map_err(|e| bad(rel, e, fix))?;
        for host in &mut manifest.hosts {
            if !macho::names_file(&host.executable_name) {
                let reason = format!("invalid executable name {:?}", host.executable_name);
                let fix = "name the executable file without a trailing slash or dot component";
                return Err(bad(rel, reason, fix));
            }
            let paths = [&mut host.bundle_dir, &mut host.executable_name];
            for path in paths.into_iter().chain(&mut host.ledger_path) {
                let named = macho::confined(path).filter(|p| p.file_name().is_some());
                *path = named.ok_or_else(|| bad(rel, "a template path leaves the pack", fix))?;
            }
        }
        if manifest.hosts.is_empty() {
            return Err(bad(rel, "no host template is listed", fix));
        }
        Ok(manifest)
    }

    /// The digests templates claim for this executable and whether any holds it
    /// as a resource. The stamper copies nothing beside a template, so the template rule
    /// stops there. No pack publishes a signature directory anywhere.
    fn claims(&mut self, src: &Path, rel: &str, dir: bool, device: bool) -> Result<Claims<'_>> {
        let path = Path::new(rel);
        let refuse = || bad(rel, "reserved iOS host entry", REMOVE_CODE);
        let seal = Path::new(&rel.to_ascii_lowercase()).ends_with("_codesignature");
        let (mut listed, mut resource) = (Vec::new(), false);
        let mut ledger = false;
        for host in &mut self.hosts {
            // Only the exact archive name can satisfy a ledger reference.
            if !dir && host.ledger_path.as_deref() == Some(path) {
                ledger = true;
                host.ledger_path = None;
            }
            if let Ok(inside) = path.strip_prefix(&host.bundle_dir) {
                macho::ios_template_source(src, inside, dir, device).ok_or_else(refuse)?;
                if inside == host.executable_name {
                    macho::ios_executable_path(inside, rel)?;
                    listed.push(host.executable_sha256.as_str());
                } else {
                    resource |= inside.file_name().is_some();
                }
            }
        }
        if ledger {
            let bytes = fs::read(src).map_err(|e| read_err(rel, e))?;
            let fix = "regenerate the ledger as a JSON map of names to byte counts";
            serde_json::from_slice::<BTreeMap<String, u64>>(&bytes)
                .map_err(|e| bad(rel, e, fix))?;
        }
        seal.then(refuse).map_or(Ok((listed, resource)), Err)
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleIndex {
    abi: u32,
    commit: String,
    target: String,
    files: BTreeMap<String, String>,
}

#[derive(Default)]
struct ModuleKit {
    index: Option<ModuleIndex>,
    files: BTreeMap<String, String>,
}

#[derive(Default)]
struct Checked {
    mobile: usize,
    host: AppleManifest,
    modules: Option<ModuleKit>,
}

impl ModuleKit {
    fn add(&mut self, path: &str, bytes: &[u8], simulator: bool) -> Result<()> {
        let name = path.strip_prefix("apple/modules/").unwrap();
        if name == "index.json" {
            self.index = Some(serde_json::from_slice(bytes).map_err(|e| bad(path, e, REPACK))?);
            return Ok(());
        }
        if !IOS_MODULE_INPUTS.contains(&name) {
            return Err(bad(path, "unexpected module kit input", REPACK));
        }
        let policy = MachoPolicy::IosObject { simulator };
        if name.ends_with(".a") {
            verify_bsd_archive(bytes, path, policy)?;
        } else if name.ends_with(".o") {
            verify_slice(CPU_TYPE_ARM64, bytes, path, policy)?;
        } else if !swift_metadata_matches(name, bytes, simulator) {
            let reason = "expected matching ARM64 Swift module metadata";
            return Err(bad(path, reason, REPACK));
        }
        self.files.insert(name.to_owned(), crate::digest(bytes));
        Ok(())
    }

    fn verify(self, host: AppleManifest, target: &str) -> Result<()> {
        let invalid = |reason: &str| bad("apple/modules/index.json", reason, REPACK);
        let index = self
            .index
            .ok_or_else(|| invalid("missing module kit index"))?;
        if index.abi != 1
            || index.target != target
            || host.target != target
            || index.commit != host.commit
            || !crate::hex(&host.commit, 40)
        {
            let reason = "module ABI, commit or target differs from the host";
            return Err(invalid(reason));
        }
        if self.files.len() != IOS_MODULE_INPUTS.len() || index.files != self.files {
            return Err(invalid("incomplete or mismatched module kit inventory"));
        }
        Ok(())
    }
}

fn swift_metadata_matches(name: &str, bytes: &[u8], simulator: bool) -> bool {
    let (module, extension) = name.split_once('.').unwrap();
    let suffix = if simulator { "-simulator" } else { "" };
    let target_ok = |triple: &str| {
        let ios = triple.strip_prefix("arm64-apple-ios");
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        ios.and_then(|s| s.strip_suffix(suffix))
            .is_some_and(|v| v.split('.').all(numeric))
    };
    if extension == "swiftmodule" {
        // In a serialized Swift module the module name precedes the target.
        // After it, a matching name might only identify an import.
        let prefix = b"arm64-apple-";
        let Some(start) = bytes.windows(prefix.len()).position(|s| s == prefix) else {
            return false;
        };
        let triple = bytes[start..].split(|b| *b == 0).next().unwrap();
        let mut declared = bytes[..start].windows(module.len());
        return bytes.starts_with(b"\xe2\x9c\xa8\x0e")
            && declared.any(|s| s == module.as_bytes())
            && std::str::from_utf8(triple).is_ok_and(target_ok);
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let prefix = "// swift-module-flags: ";
    let Some(flags) = text.lines().find_map(|line| line.strip_prefix(prefix)) else {
        return false;
    };
    let argument = |flag: &str| {
        let mut words = flags.split_ascii_whitespace();
        words.find(|&word| word == flag)?;
        let value = words.next()?;
        (value != flag && !words.any(|word| word == flag)).then_some(value)
    };
    text.starts_with("// swift-interface-format-version: ")
        && argument("-module-name") == Some(module)
        && argument("-target").is_some_and(target_ok)
}

/// Verifies every staged native binary under the archive root for `component` and `target`.
pub fn verify_directory(
    component: Component,
    root: &Path,
    target: &str,
    strict_host: bool,
) -> Result<()> {
    component.validate_pack_target(target)?;
    let mut checked = Checked::default();
    verify_walk(component, root, root, target, strict_host, &mut checked)?;
    if strict_host && component == AndroidBuilder && Target::windows(target) {
        let dex = crate::component_entry(component, target);
        let dirs = ["", "counter", "card", "editor"].map(|name| root.join(name));
        for host in dirs.into_iter().filter(|p| p.exists()) {
            for name in [dex, "unsigned.apk", "unstripped/libexact_android.so"] {
                let entry = host.join(name).metadata();
                if !entry.is_ok_and(|m| m.is_file() && m.len() > 0) {
                    let fix = "rebuild the Windows Android kit";
                    return Err(bad(name, "missing Android host input", fix));
                }
            }
        }
    }
    let hosts = &checked.host.hosts;
    if let Some(path) = hosts.iter().find_map(|h| h.ledger_path.as_ref()) {
        let fix = "match ledger_path exactly to a file in the host pack";
        return Err(bad(&path.to_string_lossy(), "no matching ledger file", fix));
    }
    let required = hosts.len().max(1);
    if let Some(modules) = checked.modules {
        modules.verify(checked.host, target)?;
    }
    let mobile = matches!(component, AndroidHost | IosHost | IosDevHost | IosSimHost);
    if mobile && checked.mobile < required {
        let reason = "mobile archive is missing a required native binary";
        let fix =
            "stage the compiled library, archive or each listed host executable before packing";
        return Err(bad(&root.to_string_lossy(), reason, fix));
    }
    Ok(())
}

fn managed_command(rel: &str, target: &str) -> bool {
    let windows = Target::windows(target);
    let (cargo, linker) = if windows {
        ("rust/bin/cargo.exe", "rust-lld.exe")
    } else {
        ("rust/bin/cargo", "rust-lld")
    };
    let file = rel.rsplit('/').next().unwrap();
    let matches = |name: &str| rel == name || windows && rel.eq_ignore_ascii_case(name);
    matches(crate::component_entry(ManagedRust, target))
        || matches(cargo)
        || (file.eq_ignore_ascii_case(linker)
            && matches(&format!("rust/lib/rustlib/{target}/bin/{linker}")))
}

fn read_err(rel: &str, e: std::io::Error) -> Refusal {
    let fix = "check file and directory permissions and retry packing";
    bad(rel, format!("cannot read payload entry: {e}"), fix)
}

fn read_prefix<const N: usize>(path: &Path, rel: &str) -> Result<([u8; N], usize)> {
    use std::io::Read;
    let fail = |e| read_err(rel, e);
    let file = fs::File::open(path).map_err(fail)?;
    let mut buf = [0; N];
    let n = std::io::copy(&mut file.take(N as u64), &mut &mut buf[..]).map_err(fail)?;
    Ok((buf, n as usize))
}

fn verify_walk(
    component: Component,
    root: &Path,
    dir: &Path,
    target: &str,
    strict_host: bool,
    checked: &mut Checked,
) -> Result<()> {
    let unreadable = |e| read_err(&dir.to_string_lossy(), e);
    let mut paths = fs::read_dir(dir)
        .map_err(unreadable)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(unreadable)?;
    let device = component == IosDevHost;
    let apple_dev = device || component == IosSimHost;
    // Visit the inventory first, through the same link checks as the rest of the pack.
    let manifest = apple_dev.then(|| root.join("apple/manifest.json"));
    let first = |path: &Path| manifest.as_ref().is_some_and(|m| m.starts_with(path));
    paths.sort_unstable_by(|a, b| (!first(a), a).cmp(&(!first(b), b)));
    for path in paths {
        let name = crate::archive_name(root, &path).map_err(|e| {
            let fix = "use relative UTF-8 archive paths without colons or backslashes";
            bad(&path.to_string_lossy(), e.reason, fix)
        })?;
        let rel = name.as_str();
        let meta = fs::symlink_metadata(&path).map_err(|e| read_err(rel, e))?;
        if crate::is_link(&meta) {
            let reason = "symlink or reparse point is forbidden in a toolchain payload";
            let fix = "copy the target regular file instead of staging a symlink";
            return Err(bad(rel, reason, fix));
        }
        if !meta.is_dir() && !meta.is_file() {
            let reason = "non-regular file is forbidden in a toolchain payload";
            let fix = "stage only regular files before packing";
            return Err(bad(rel, reason, fix));
        }
        let (listed, held) = match apple_dev {
            true => checked.host.claims(&path, rel, meta.is_dir(), device)?,
            false => (Vec::new(), false),
        };
        if apple_dev && rel == "apple/modules" {
            if !meta.is_dir() {
                return Err(bad(rel, "expected module kit directory", REPACK));
            }
            checked.modules = Some(ModuleKit::default());
        }
        if meta.is_dir() {
            if apple_dev && rel.starts_with("apple/modules/") {
                return Err(bad(rel, "unexpected directory in module kit", REPACK));
            }
            verify_walk(component, root, &path, target, strict_host, checked)?;
            continue;
        }
        let read_all = || fs::read(&path).map_err(|e| read_err(rel, e));
        match component {
            AndroidHost => {
                let is_elf = is_android_so_path(rel)
                    || matches!(read_prefix::<4>(&path, rel)?, (m, 4) if &m == b"\x7fELF");
                if is_elf {
                    verify_android_so(&read_all()?, rel)?;
                    checked.mobile += 1;
                } else if !is_metadata_path(rel) {
                    let detail = "unrecognized non-metadata file in android-host payload";
                    let fix =
                        "stage only verified AArch64 .so libraries and allowed metadata files";
                    return Err(bad(rel, detail, fix));
                }
            }
            IosHost if is_metadata_path(rel) => {}
            IosHost => {
                verify_ios_binary(&read_all()?, rel, rel.ends_with(".a"))?;
                checked.mobile += 1;
            }
            IosDevHost | IosSimHost => {
                let simulator = component == IosSimHost;
                if rel.starts_with("apple/modules/") {
                    let kit = checked.modules.get_or_insert_default();
                    kit.add(rel, &read_all()?, simulator)?;
                } else if rel == "apple/manifest.json" {
                    checked.host = AppleManifest::read(&read_all()?, rel)?;
                } else if rel.ends_with(".swiftmodule") || rel.ends_with(".swiftinterface") {
                    return Err(bad(rel, "Swift module outside the module kit", REPACK));
                } else if !listed.is_empty() {
                    if held {
                        return Err(bad(rel, "unlisted code in iOS host", SEPARATE));
                    }
                    let bytes = read_all()?;
                    let policy = MachoPolicy::IosTemplate { simulator };
                    verify_macho(&bytes, rel, policy, false)?;
                    let digest = crate::digest(&bytes);
                    if listed.iter().any(|&sha| sha != digest) {
                        let fix = "set executable_sha256 to the SHA-256 of the unsigned executable";
                        return Err(bad(rel, "stale digest in apple/manifest.json", fix));
                    }
                    checked.mobile += listed.len();
                } else if !resource(&path, &meta, rel, held)? {
                    if held {
                        return Err(bad(rel, "unlisted code in iOS host", REMOVE_CODE));
                    }
                    verify_ios_unsigned_binary(&read_all()?, rel, simulator)?;
                }
            }
            Core | AndroidBuilder | MacosHost | Javascript | Typescript | WebBake | ManagedRust => {
                let windows = Target::windows(target);
                let is_bin = match component {
                    ManagedRust => managed_command(rel, target),
                    Typescript => crate::typescript_commands(target).contains(&rel),
                    WebBake => rel == crate::component_entry(component, target),
                    _ => rel.starts_with("bin/"),
                };
                if matches!(component, ManagedRust | WebBake | Typescript)
                    && is_bin
                    && strict_host
                    && !crate::archive_executable(&path, &meta, target)
                {
                    let detail = "toolchain command lacks executable permission";
                    let fix = "stage the executable with its execute bits set";
                    return Err(bad(rel, detail, fix));
                }
                if is_bin
                    && (strict_host || windows || {
                        let (magic, n) = read_prefix::<8>(&path, rel)?;
                        has_native_magic(&magic[..n])
                    })
                {
                    let bytes = read_all()?;
                    let ext = path.extension().unwrap_or_default();
                    if windows && ext.eq_ignore_ascii_case("dll") {
                        verify_windows_image(&bytes, rel, true, target)?;
                    } else {
                        verify_host_executable(&bytes, target, rel)?;
                    }
                } else if component != ManagedRust && is_android_so_path(rel) {
                    verify_android_so(&read_all()?, rel)?;
                }
            }
            Browser | WebMotion | GameEngine | DebugSymbols => {}
        }
    }
    Ok(())
}

struct LoadSeg {
    offset: u64,
    vaddr: u64,
    filesz: u64,
}

fn parse_elf64_segments(
    bytes: &[u8],
    path: &str,
    want_machine: u16,
    allowed_types: &[u16],
    min_load_align: Option<u64>,
) -> Result<(Vec<LoadSeg>, Option<(usize, usize)>)> {
    let fix = "rebuild the ELF64 binary for the target architecture and linker flags";
    if bytes.len() < 64 || !bytes.starts_with(b"\x7fELF\x02\x01\x01") {
        return Err(bad(path, "not an ELF64 little-endian binary", fix));
    }
    let e_type = u16_le(bytes, 16).ok_or_else(|| bad(path, "truncated e_type", fix))?;
    let e_machine = u16_le(bytes, 18).ok_or_else(|| bad(path, "truncated e_machine", fix))?;
    let e_version = u32_le(bytes, 20).ok_or_else(|| bad(path, "truncated e_version", fix))?;
    let e_phoff = u64_le(bytes, 32).ok_or_else(|| bad(path, "truncated e_phoff", fix))?;
    let e_phentsize = u16_le(bytes, 54).ok_or_else(|| bad(path, "truncated e_phentsize", fix))?;
    let e_phnum = u16_le(bytes, 56).ok_or_else(|| bad(path, "truncated e_phnum", fix))?;
    if e_version != 1
        || !allowed_types.contains(&e_type)
        || e_machine != want_machine
        || e_phentsize != 56
        || e_phnum == 0
        || e_phnum == 0xFFFF
    {
        return Err(bad(
            path,
            format!(
                "unexpected ELF64 header (type={e_type}, machine={e_machine}, phnum={e_phnum})"
            ),
            fix,
        ));
    }
    let table_len = u64::from(e_phnum) * 56;
    let table_end = e_phoff
        .checked_add(table_len)
        .filter(|&end| end <= bytes.len() as u64)
        .ok_or_else(|| bad(path, "program header table exceeds file bounds", fix))?;
    let headers = &bytes[e_phoff as usize..table_end as usize];
    let mut loads = Vec::new();
    let mut dynamic = None;
    for (idx, h) in headers.chunks_exact(56).enumerate() {
        let p_type = u32_le(h, 0).unwrap();
        let p_offset = u64_le(h, 8).unwrap();
        let p_vaddr = u64_le(h, 16).unwrap();
        let p_filesz = u64_le(h, 32).unwrap();
        let p_memsz = u64_le(h, 40).unwrap();
        let p_align = u64_le(h, 48).unwrap();
        let file_end = p_offset
            .checked_add(p_filesz)
            .filter(|&end| end <= bytes.len() as u64)
            .ok_or_else(|| {
                bad(
                    path,
                    format!("program header #{idx} exceeds file bounds"),
                    fix,
                )
            })?;
        if p_type == 1 {
            if p_filesz > p_memsz || p_vaddr.checked_add(p_memsz).is_none() {
                return Err(bad(
                    path,
                    format!("PT_LOAD #{idx} has invalid memory bounds"),
                    fix,
                ));
            }
            if let Some(min_align) = min_load_align {
                if p_align < min_align
                    || !p_align.is_power_of_two()
                    || p_offset % p_align != p_vaddr % p_align
                {
                    return Err(bad(
                        path,
                        format!("PT_LOAD #{idx} alignment {p_align} fails 16 KiB requirement"),
                        "relink with -Wl,-z,max-page-size=16384",
                    ));
                }
            } else if p_align > 1
                && (!p_align.is_power_of_two() || p_offset % p_align != p_vaddr % p_align)
            {
                return Err(bad(
                    path,
                    format!("PT_LOAD #{idx} has invalid alignment {p_align}"),
                    fix,
                ));
            }
            loads.push(LoadSeg {
                offset: p_offset,
                vaddr: p_vaddr,
                filesz: p_filesz,
            });
        } else if p_type == 2 {
            if dynamic.is_some() {
                return Err(bad(
                    path,
                    "ELF64 binary declares multiple PT_DYNAMIC program headers",
                    fix,
                ));
            }
            if p_filesz < 16 || p_filesz % 16 != 0 {
                return Err(bad(path, "PT_DYNAMIC has invalid size", fix));
            }
            dynamic = Some((p_offset as usize, file_end as usize));
        }
    }
    if loads.is_empty() {
        return Err(bad(path, "ELF64 binary has no PT_LOAD segments", fix));
    }
    Ok((loads, dynamic))
}

fn read_elf_dynamic_strings<'a>(
    bytes: &'a [u8],
    loads: &[LoadSeg],
    dyn_range: (usize, usize),
    path: &str,
) -> Result<(Vec<&'a str>, Vec<&'a str>, bool)> {
    let fix = "relink without forbidden DT_RPATH/DT_RUNPATH or non-public libraries";
    let dyn_slice = &bytes[dyn_range.0..dyn_range.1];
    let mut strtab_vaddr: Option<u64> = None;
    let mut strsz: Option<u64> = None;
    let mut needed_offs = Vec::new();
    let mut runpath_offs = Vec::new();
    let mut has_rpath = false;
    let mut saw_null = false;
    for entry in dyn_slice.chunks_exact(16) {
        let tag = i64::from_le_bytes(entry[0..8].try_into().unwrap());
        let val = u64::from_le_bytes(entry[8..16].try_into().unwrap());
        match tag {
            0 => {
                saw_null = true;
                break;
            }
            1 => needed_offs.push(val),
            5 => strtab_vaddr = Some(val),
            10 => strsz = Some(val),
            15 => has_rpath = true,
            29 => runpath_offs.push(val),
            _ => {}
        }
    }
    if !saw_null {
        return Err(bad(path, "PT_DYNAMIC is not terminated by DT_NULL", fix));
    }
    if needed_offs.is_empty() && runpath_offs.is_empty() {
        return Ok((Vec::new(), Vec::new(), has_rpath));
    }
    let vaddr = strtab_vaddr.ok_or_else(|| bad(path, "DT_STRTAB is missing", fix))?;
    let size = strsz.ok_or_else(|| bad(path, "DT_STRSZ is missing", fix))?;
    let seg = loads
        .iter()
        .find(|s| vaddr >= s.vaddr && s.vaddr.checked_add(s.filesz).is_some_and(|end| vaddr < end))
        .ok_or_else(|| {
            bad(
                path,
                "DT_STRTAB does not map into any PT_LOAD file range",
                fix,
            )
        })?;
    let rel = vaddr - seg.vaddr;
    let file_off = seg
        .offset
        .checked_add(rel)
        .ok_or_else(|| bad(path, "DT_STRTAB file offset overflow", fix))?;
    let seg_file_end = seg
        .offset
        .checked_add(seg.filesz)
        .ok_or_else(|| bad(path, "PT_LOAD file range overflow", fix))?;
    let str_end = file_off
        .checked_add(size)
        .filter(|&end| end <= seg_file_end && end <= bytes.len() as u64)
        .ok_or_else(|| bad(path, "DT_STRTAB + DT_STRSZ exceeds PT_LOAD file range", fix))?;
    let strtab = &bytes[file_off as usize..str_end as usize];
    let read_cstr = |off: u64| -> Result<&'a str> {
        let start = usize::try_from(off).map_err(|_| bad(path, "string offset overflow", fix))?;
        let tail = strtab
            .get(start..)
            .ok_or_else(|| bad(path, "dynamic string offset out of bounds", fix))?;
        let nul = tail
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| bad(path, "unterminated dynamic string", fix))?;
        std::str::from_utf8(&tail[..nul]).map_err(|_| bad(path, "non-UTF-8 dynamic string", fix))
    };
    let mut needed = Vec::with_capacity(needed_offs.len());
    for off in needed_offs {
        needed.push(read_cstr(off)?);
    }
    let mut runpaths = Vec::with_capacity(runpath_offs.len());
    for off in runpath_offs {
        runpaths.push(read_cstr(off)?);
    }
    Ok((needed, runpaths, has_rpath))
}

/// Verifies an Android AArch64 shared object (16 KiB PT_LOAD, no RPATH/RUNPATH, public NDK DT_NEEDED).
pub fn verify_android_so(bytes: &[u8], path: &str) -> Result<()> {
    let (loads, dynamic) = parse_elf64_segments(bytes, path, 183, &[3], Some(PAGE_16K))?;
    let dyn_range = dynamic.ok_or_else(|| {
        bad(
            path,
            "Android shared library lacks PT_DYNAMIC segment",
            "relink the Android shared object with NDK clang",
        )
    })?;
    let (needed, runpaths, has_rpath) = read_elf_dynamic_strings(bytes, &loads, dyn_range, path)?;
    if has_rpath || !runpaths.is_empty() {
        return Err(bad(
            path,
            "Android shared object carries forbidden DT_RPATH or DT_RUNPATH",
            "strip RPATH/RUNPATH linker flags when building Android libraries",
        ));
    }
    for lib in &needed {
        if !ANDROID_NDK_ALLOWED.contains(lib) {
            return Err(bad(
                path,
                format!("Android shared object links disallowed DT_NEEDED '{lib}'"),
                "link only public Android NDK libraries or statically link the dependency",
            ));
        }
    }
    Ok(())
}

fn verify_macho(bytes: &[u8], path: &str, policy: MachoPolicy, archive_slices: bool) -> Result<()> {
    use MachoPolicy::{IosArchiveOrBinary, MacHost};
    let fix = "rebuild the universal Mach-O binary with a valid ARM64 slice";
    let check = |cpu, slice: &[u8]| {
        if cpu != CPU_TYPE_ARM64 && matches!(policy, MacHost | IosArchiveOrBinary) {
            Ok(())
        } else if archive_slices && slice.starts_with(b"!<arch>\n") {
            verify_bsd_archive(slice, path, policy)
        } else {
            verify_slice(cpu, slice, path, policy)
        }
    };
    visit_slices(bytes, |detail| bad(path, detail, fix), check)
}

fn verify_bsd_archive(bytes: &[u8], path: &str, policy: MachoPolicy) -> Result<()> {
    let fix = "rebuild the static archive with ARM64 Mach-O object members";
    if !bytes.starts_with(b"!<arch>\n") {
        return Err(bad(path, "not a BSD static archive", fix));
    }
    let mut pos = 8usize;
    let mut members = 0usize;
    while pos < bytes.len() {
        if pos + 60 > bytes.len() {
            return Err(bad(path, "truncated archive member header", fix));
        }
        let header = &bytes[pos..pos + 60];
        if &header[58..60] != b"`\n" {
            return Err(bad(path, "malformed archive member header terminator", fix));
        }
        let raw_name = std::str::from_utf8(&header[0..16])
            .map_err(|_| bad(path, "non-UTF-8 archive member name", fix))?
            .trim_end();
        let size_str = std::str::from_utf8(&header[48..58])
            .map_err(|_| bad(path, "non-UTF-8 archive member size", fix))?
            .trim();
        let member_size: usize = size_str.parse().map_err(|_| {
            let reason = format!("invalid archive member size {size_str:?}");
            bad(path, reason, fix)
        })?;
        let data_start = pos + 60;
        let data_end = data_start
            .checked_add(member_size)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| bad(path, "archive member exceeds file bounds", fix))?;
        let payload = &bytes[data_start..data_end];
        let (name, body) = if let Some(rest) = raw_name.strip_prefix("#1/") {
            let name_len: usize = rest
                .parse()
                .map_err(|_| bad(path, format!("invalid BSD extended name {raw_name:?}"), fix))?;
            if name_len > payload.len() {
                return Err(bad(path, "BSD extended name exceeds member size", fix));
            }
            let ext = std::str::from_utf8(&payload[..name_len])
                .map_err(|_| bad(path, "non-UTF-8 BSD extended member name", fix))?
                .trim_end_matches(['\0', ' ']);
            (ext, &payload[name_len..])
        } else {
            (raw_name.trim_end_matches(['\0', ' ']), payload)
        };
        let is_meta = matches!(
            name,
            "__.SYMDEF" | "__.SYMDEF SORTED" | "/" | "/SYM64/" | "//"
        );
        if !is_meta {
            verify_slice(CPU_TYPE_ARM64, body, path, policy)?;
            members += 1;
        }
        pos = data_end;
        if member_size % 2 == 1 && pos < bytes.len() {
            if bytes[pos] != b'\n' {
                return Err(bad(path, "invalid odd-size archive padding byte", fix));
            }
            pos += 1;
        }
    }
    if members == 0 {
        return Err(bad(path, "static archive contains no object members", fix));
    }
    Ok(())
}

/// Verifies an iOS ARM64 Mach-O binary, universal fat binary, or BSD/GNU static archive.
pub fn verify_ios_binary(bytes: &[u8], path: &str, is_archive: bool) -> Result<()> {
    if bytes.starts_with(b"!<arch>\n") {
        return verify_bsd_archive(bytes, path, MachoPolicy::IosArchiveOrBinary);
    }
    verify_macho(bytes, path, MachoPolicy::IosArchiveOrBinary, is_archive)
}

/// Verifies an unsigned prebuilt iOS device (`simulator == false`) or iOS Simulator
/// (`simulator == true`) ARM64 Mach-O binary (`LLP 1242` D1).
pub fn verify_ios_unsigned_binary(bytes: &[u8], path: &str, simulator: bool) -> Result<()> {
    let policy = MachoPolicy::IosUnsigned { simulator };
    verify_macho(bytes, path, policy, false)
}

fn is_allowed_linux_runpath_entry(entry: &str) -> bool {
    entry == "$ORIGIN"
        || entry.starts_with("$ORIGIN/")
        || matches!(entry, "/lib" | "/usr/lib" | "/lib64" | "/usr/lib64")
}

fn verify_linux_elf_host(bytes: &[u8], want_machine: u16, path: &str) -> Result<()> {
    let (loads, dynamic) = parse_elf64_segments(bytes, path, want_machine, &[2, 3], None)?;
    if let Some(dyn_range) = dynamic {
        let (_, runpaths, has_rpath) = read_elf_dynamic_strings(bytes, &loads, dyn_range, path)?;
        if has_rpath {
            return Err(bad(
                path,
                "Linux executable carries forbidden deprecated DT_RPATH",
                "relink without -Wl,-rpath or use $ORIGIN-rooted DT_RUNPATH",
            ));
        }
        for rp in &runpaths {
            for entry in rp.split(':') {
                if !entry.is_empty() && !is_allowed_linux_runpath_entry(entry) {
                    return Err(bad(
                        path,
                        format!("Linux executable carries host DT_RUNPATH entry '{entry}'"),
                        "relink so DT_RUNPATH contains only $ORIGIN or standard system paths",
                    ));
                }
            }
        }
    }
    Ok(())
}

fn verify_windows_image(bytes: &[u8], path: &str, dll: bool, target: &str) -> Result<()> {
    let (arch, expected) = if target == Target::WindowsArm64.tag() {
        ("aarch64", 0xaa64)
    } else {
        ("x86_64", 0x8664)
    };
    let fix = if dll {
        "rebuild the library as a Windows DLL for this processor"
    } else {
        "rebuild the executable as a Windows PE32+ binary for this processor"
    };
    let invalid = |reason: &str| bad(path, reason, fix);
    if !bytes.starts_with(b"MZ") {
        return Err(invalid("missing Windows DOS signature"));
    }
    let pe = u32_le(bytes, 60)
        .filter(|offset| *offset >= 64)
        .and_then(|offset| bytes.get(offset as usize..))
        .filter(|pe| pe.len() >= 24 && pe.starts_with(b"PE\0\0"))
        .ok_or_else(|| invalid("missing or truncated PE/COFF header"))?;
    let machine = u16_le(pe, 4).unwrap();
    if machine != expected {
        return Err(bad(
            path,
            format!("Windows PE machine 0x{machine:04x} is not {arch} (0x{expected:04x})"),
            fix,
        ));
    }
    let flags = u16_le(pe, 22).unwrap();
    if flags & 0x0002 == 0 || (flags & 0x2000 != 0) != dll {
        return Err(invalid(
            "PE image characteristics disagree with the staged file's executable or library role",
        ));
    }

    let header_end = 24 + usize::from(u16_le(pe, 20).unwrap());
    let header = pe
        .get(24..header_end)
        .filter(|h| h.len() >= 112 && u16_le(h, 0) == Some(0x20b))
        .ok_or_else(|| invalid("missing or truncated PE32+ optional header"))?;
    if u32_le(header, 108).unwrap() as usize > (header.len() - 112) / 8 {
        return Err(invalid("PE data directories exceed the optional header"));
    }
    let count = usize::from(u16_le(pe, 6).unwrap());
    let sections = pe
        .get(header_end..header_end + 40 * count)
        .filter(|_| (1..=96).contains(&count))
        .ok_or_else(|| invalid("missing or truncated PE section table"))?;
    let entry = u32_le(header, 16).unwrap();
    let mut has_entry = false;
    for section in sections.chunks_exact(40) {
        let raw_size = u32_le(section, 16).unwrap();
        let raw_start = u32_le(section, 20).unwrap();
        if raw_size != 0
            && (raw_start == 0 || u64::from(raw_start) + u64::from(raw_size) > bytes.len() as u64)
        {
            return Err(invalid("PE section data exceeds file bounds"));
        }
        let rva = u32_le(section, 12).unwrap();
        if u32_le(section, 36).unwrap() & 0x20000000 != 0
            && entry
                .checked_sub(rva)
                .is_some_and(|offset| offset < raw_size)
        {
            has_entry = true;
        }
    }
    if !(dll && entry == 0) && (entry == 0 || !has_entry) {
        return Err(invalid(
            "PE entry point is outside the file-backed executable sections",
        ));
    }
    Ok(())
}

/// Verifies a host executable (`bin/exact` or `bin/bun`) for `target`.
pub fn verify_host_executable(bytes: &[u8], target: &str, path: &str) -> Result<()> {
    match Target::parse(target)? {
        Target::LinuxX64 => verify_linux_elf_host(bytes, 62, path),
        Target::LinuxArm64 => verify_linux_elf_host(bytes, 183, path),
        Target::MacArm64 => verify_macho(bytes, path, MachoPolicy::MacHost, false),
        Target::WindowsX64 | Target::WindowsArm64 => {
            verify_windows_image(bytes, path, false, target)
        }
    }
}

/// Beside the templates a script or an execute bit is no fault. Native code there
/// is still published, so the caller requires an unsigned binary for the platform.
fn resource(path: &Path, meta: &fs::Metadata, rel: &str, held: bool) -> Result<bool> {
    let (prefix, n) = read_prefix::<8>(path, rel)?;
    let script = !held && prefix.starts_with(b"#!");
    Ok(script || macho::ios_resource(&prefix[..n], held && macho::executable_bit(meta)))
}

/// A resource may not hide native code just by dropping its execute bit.
pub fn unsigned_ios_file(path: &Path, code: bool) -> bool {
    if code {
        return fs::read(path)
            .is_ok_and(|b| verify_ios_unsigned_binary(&b, "bundle", false).is_ok());
    }
    path.metadata()
        .is_ok_and(|meta| resource(path, &meta, "bundle", true).unwrap_or(false))
}
