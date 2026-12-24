//! One table of host packs for the catalogue verifier and the stamper (LLP 1242 D1, D3).
//! The stamp suite checks the rows it names on every change. The CLI suite checks all.

use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest, HOST_MANIFEST_REL_PATH};
use exact_apple_stamp::stamp::{stamp, StampRequest};
use exact_apple_stamp::SdkTarget;
use exact_toolchain::{payload::verify_directory, Component};
use exact_toolchain_api::{macho::ios_template_entry, HostEnvironment, Target};
use serde_json::Value;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

// The stamper needs just the Mach-O load commands. Section names in ordinary
// data are harmless, even when they spell both entitlement section names.
pub fn executable(sdk: SdkTarget, sections: &[&str], signed: bool) -> Vec<u8> {
    let count = sections.len() as u32;
    let segment = 72 + 80 * count;
    let size = segment + 24 + if signed { 16 } else { 0 };
    let header = [
        0xfeed_facf,
        0x0100_000c,
        0,
        2,
        2 + u32::from(signed),
        size,
        0,
        0,
    ];
    let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend(0x19u32.to_le_bytes());
    bytes.extend(segment.to_le_bytes());
    bytes.extend(b"__TEXT");
    bytes.resize(32 + 64, 0);
    bytes.extend(count.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    for name in sections {
        let mut section = [0; 80];
        section[..name.len()].copy_from_slice(name.as_bytes());
        section[16..22].copy_from_slice(b"__TEXT");
        bytes.extend(section);
    }
    let platform = match sdk {
        SdkTarget::Device => 2,
        SdkTarget::Simulator => 7,
    };
    bytes.extend(
        [0x32, 24, platform, 0, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    if signed {
        bytes.extend(
            [0x1d, 16, 32 + size, 16]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
    }
    bytes.extend(b"__entitlements\0__ents_der\0");
    bytes
}

pub fn universal(mut intel: Vec<u8>, arm: &[u8], wide: bool, little: bool) -> Vec<u8> {
    const INTEL: u32 = 0x0100_0007;
    intel[4..8].copy_from_slice(&INTEL.to_le_bytes());
    let word = if little {
        u32::to_le_bytes
    } else {
        u32::to_be_bytes
    };
    let field = if little {
        u64::to_le_bytes
    } else {
        u64::to_be_bytes
    };
    let mut bytes = word(if wide { 0xcafe_babf } else { 0xcafe_babe }).to_vec();
    bytes.extend(word(2));
    for (cpu, offset, size) in [(INTEL, 128, intel.len()), (0x0100_000c, 512, arm.len())] {
        bytes.extend(word(cpu));
        bytes.extend(word(0));
        if wide {
            bytes.extend(field(offset));
            bytes.extend(field(size as u64));
            bytes.extend(field(0));
        } else {
            bytes.extend(word(offset as u32));
            bytes.extend(word(size as u32));
            bytes.extend(word(0));
        }
    }
    bytes.resize(128, 0);
    bytes.extend(intel);
    bytes.resize(512, 0);
    bytes.extend(arm);
    bytes
}

fn plain(sdk: SdkTarget) -> Vec<u8> {
    executable(sdk, &["__text"], false)
}

fn library(sdk: SdkTarget, sections: &[&str]) -> Vec<u8> {
    let mut bytes = executable(sdk, sections, false);
    bytes[12..16].copy_from_slice(&6u32.to_le_bytes());
    bytes
}

enum Input<'a> {
    /// The pack as built.
    Clean,
    /// These bytes with mode 0644.
    Data(&'static [u8]),
    /// These bytes with mode 0751.
    Runnable(&'static [u8]),
    /// Bytes made for the row's SDK, with mode 0644.
    Made(fn(SdkTarget) -> Vec<u8>),
    /// Executable as listed in the pack and as sealed by the signer.
    Executable(&'a str, &'a str),
    Directory,
    /// A link to the template's executable.
    Link,
    /// A change to the manifest and to the files it names.
    Edit(fn(&Path, &mut Value)),
}
use Input::*;

enum Mark {
    Plain,
    /// Every check accepted this pack before the template rule (commit 30e7872fb8).
    /// Neither check may refuse it.
    Worked,
    /// The catalogue checks more than stamping one selected template requires.
    Stricter(&'static str),
}
use Mark::*;

fn spare(root: &Path, manifest: &mut Value, bundle: Option<&str>, executable: &str) {
    let mut host = manifest["hosts"][0].clone();
    let from = root
        .join(host["bundle_dir"].as_str().unwrap())
        .join("Hello");
    if let Some(bundle) = bundle {
        host["bundle_dir"] = bundle.into();
    }
    let to = root.join(host["bundle_dir"].as_str().unwrap());
    fs::create_dir_all(&to).unwrap();
    if !to.join(executable).exists() {
        fs::copy(from, to.join(executable)).unwrap();
    }
    host["id"] = "spare".into();
    host["executable_name"] = executable.into();
    manifest["hosts"].as_array_mut().unwrap().push(host);
}

fn prefix(manifest: &mut Value, field: &str, with: &str) {
    let value = &mut manifest["hosts"][0][field];
    *value = format!("{with}{}", value.as_str().unwrap()).into();
}

fn ledger(root: &Path, manifest: &mut Value, host: usize, file: &str, listed: &str) {
    write(&root.join("apple").join(file), b"{}", 0o644);
    manifest["hosts"][0]["ledger_path"] = format!("apple/{file}").into();
    spare(root, manifest, Some("apple/spare/Spare.app"), "Hello");
    manifest["hosts"][host]["ledger_path"] = format!("apple/{listed}").into();
}

/// Name, place, input, both answers on device and then on Simulator, and a mark.
/// A place is a path inside the template, or after `@/` beside it. Without a
/// place the input replaces the executable. An answer pair gives the catalogue
/// first and the stamper second.
const ROWS: &[(&str, &str, Input<'static>, &str, Mark)] = &[
    ("clean", "", Clean, "YY YY", Worked),
    (
        "granted",
        "Frameworks/Granted.framework/Granted",
        Made(|sdk| library(sdk, &["__entitlements", "__ents_der"])),
        "NN NN",
        Plain,
    ),
    (
        "appex",
        "PlugIns/Widget.appex/Widget",
        Made(plain),
        "NN NN",
        Plain,
    ),
    (
        "framework",
        "Frameworks/Kit.framework/Kit",
        Made(|sdk| library(sdk, &["__text"])),
        "NN NN",
        Plain,
    ),
    ("bare", "Extra", Made(plain), "NN NN", Plain),
    (
        "dylib",
        "libExtra.dylib",
        Made(|sdk| library(sdk, &["__text"])),
        "NN NN",
        Plain,
    ),
    ("plist_code", "Info.plist", Made(plain), "NN NN", Plain),
    ("disguised", "Data/Info.plist", Made(plain), "NN NN", Plain),
    (
        "signed",
        "PlugIns/Widget.appex/Widget",
        Made(|sdk| executable(sdk, &[], true)),
        "NN NN",
        Plain,
    ),
    (
        "loosefw",
        "Kit.framework/Kit",
        Made(|sdk| library(sdk, &["__text"])),
        "NN NN",
        Plain,
    ),
    (
        "signedfw",
        "Frameworks/Kit.framework/Kit",
        Made(|sdk| executable(sdk, &[], true)),
        "NN NN",
        Plain,
    ),
    (
        "emptyfw",
        "Frameworks/Kit.framework/Kit",
        Data(b""),
        "NN NN",
        Plain,
    ),
    ("emptykit", "Art.bundle/Kit", Data(b""), "YY YY", Plain),
    ("empty", "zero.bin", Data(b""), "YY YY", Plain),
    ("zeroheader", "zero.dat", Data(&[0; 32]), "YY YY", Plain),
    ("short", "cut.bin", Data(b"\xcf\xfa\xed"), "YY YY", Plain),
    (
        "truncated",
        "truncated.bin",
        Made(|sdk| plain(sdk)[..12].to_vec()),
        "NN NN",
        Plain,
    ),
    (
        "magic",
        "Art.bundle/pixels.bin",
        Data(b"\xcf\xfa\xed\xfepixels"),
        "NN NN",
        Plain,
    ),
    (
        "magic_txt",
        "Art.bundle/pixels.txt",
        Data(b"\xcf\xfa\xed\xfepixels"),
        "NN NN",
        Plain,
    ),
    (
        "fatmagic",
        "Art.bundle/icon.png",
        Data(b"\xca\xfe\xba\xbeabcd"),
        "NN NN",
        Plain,
    ),
    (
        "magic32",
        "Art.bundle/file.txt",
        Data(b"\xfe\xed\xfa\xce"),
        "NN NN",
        Plain,
    ),
    (
        "fat",
        "unknown.qxyz",
        Made(|sdk| universal(plain(sdk), &plain(sdk), false, false)),
        "NN NN",
        Plain,
    ),
    ("thin", "sound.pq7", Made(plain), "NN NN", Plain),
    (
        "script",
        "art.txt",
        Data(b"#!/bin/sh\nexit 0\n"),
        "NN NN",
        Plain,
    ),
    ("execute", "mode.txt", Runnable(b"plain"), "NN NN", Plain),
    ("symlink", "Copy", Link, "NN NN", Plain),
    ("copied", "Copy", Made(plain), "NN NN", Plain),
    (
        "png",
        "Art.bundle/p.png",
        Data(b"\x89PNG\r\n\x1a\nplain"),
        "YY YY",
        Plain,
    ),
    ("bundle", "Art.bundle/a.txt", Data(b"abc"), "YY YY", Worked),
    // A top-level Resources directory changes how codesign interprets the bundle.
    (
        "resources_file",
        "Resources",
        Data(b"file"),
        "YY YY",
        Worked,
    ),
    ("empty_resources", "Resources/a", Directory, "YY YY", Plain),
    (
        "resource_collision",
        "Resources/Hello",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "resource_case",
        "Resources/hello",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "resource_plan",
        "Resources/hello.plan",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "resource_nested",
        "Resources/Resources/x",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "resources",
        "Resources/Art.bundle/a.txt",
        Data(b"abc"),
        "YY YY",
        Worked,
    ),
    (
        "res_png",
        "Resources/Art.bundle/a.png",
        Data(b"abc"),
        "YY YY",
        Plain,
    ),
    (
        "res_code",
        "Resources/Art.bundle/Extras",
        Made(plain),
        "NN NN",
        Plain,
    ),
    ("art_code", "Art.bundle/Extra", Made(plain), "NN NN", Plain),
    ("meta", "PkgInfo", Data(b"APPL????"), "YY YY", Worked),
    ("app", "Child.app/Info.plist", Data(b"meta"), "NN NN", Plain),
    ("xpc", "Art.bundle/Extra.xPc", Directory, "NN NN", Plain),
    (
        "plugin",
        "Data/Foo.plugin/x.txt",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "mixed",
        "Data/Widget.ApPeX/Info.plist",
        Data(b"x"),
        "NN NN",
        Plain,
    ),
    (
        "profile",
        "embedded.mobileprovision",
        Data(b""),
        "NN NN",
        Plain,
    ),
    (
        "seal",
        "_CodeSignature/CodeResources",
        Data(b""),
        "NN NN",
        Plain,
    ),
    (
        "sealcase",
        "_codesignature/x.json",
        Data(b"{}"),
        "NN NN",
        Plain,
    ),
    ("code_resources", "CodeResources", Data(b""), "NN NN", Plain),
    ("ar", "Data/p.txt", Data(b"!<arch>\n"), "NN NN", Plain),
    ("elf", "Data/icon.txt", Data(b"\x7fELF"), "NN NN", Plain),
    (
        "swift",
        "Data/Doc.swiftinterface",
        Data(b"foo"),
        "NY NY",
        Stricter("The catalogue keeps Swift interfaces in the module kit."),
    ),
    // A device build signs each entry of `Frameworks` as a framework.
    (
        "fw_png",
        "Frameworks/Art.bundle/icon.png",
        Data(b"abc"),
        "NN YY",
        Plain,
    ),
    (
        "fw_txt",
        "Frameworks/note.txt",
        Data(b"abc"),
        "NN YY",
        Plain,
    ),
    ("fw_zero", "Frameworks/Kit", Data(b""), "NN YY", Plain),
    (
        "fw_file",
        "Frameworks",
        Data(b"not a directory"),
        "NN YY",
        Plain,
    ),
    ("fw_empty", "Frameworks", Directory, "YY YY", Worked),
    (
        "fw_dot",
        "Frameworks/.DS_Store",
        Data(b"abc"),
        "NN YY",
        Plain,
    ),
    (
        "fw_subdir",
        "Frameworks/Art.bundle",
        Directory,
        "NN YY",
        Plain,
    ),
    // The stamper writes these two names as files.
    (
        "info_dir",
        "Info.plist/abc.png",
        Data(b"abc"),
        "NN NN",
        Plain,
    ),
    (
        "plan_dir",
        "hello.plan/notes.txt",
        Data(b"abc"),
        "NN NN",
        Plain,
    ),
    (
        "main_fat",
        "",
        Made(|sdk| universal(plain(sdk), &plain(sdk), false, false)),
        "YY YY",
        Worked,
    ),
    (
        "main_signed_intel",
        "",
        Made(|sdk| universal(executable(sdk, &[], true), &plain(sdk), false, false)),
        "NN NN",
        Plain,
    ),
    (
        "main_der_intel",
        "",
        Made(|sdk| {
            universal(
                executable(sdk, &["__ents_der"], false),
                &plain(sdk),
                true,
                false,
            )
        }),
        "NN NN",
        Plain,
    ),
    (
        "main_der",
        "",
        Made(|sdk| executable(sdk, &["__ents_der"], false)),
        "NN NN",
        Plain,
    ),
    (
        "main_entitlements",
        "",
        Made(|sdk| executable(sdk, &["__text", "__entitlements"], false)),
        "NN NN",
        Plain,
    ),
    (
        "main_dylib",
        "",
        Made(|sdk| library(sdk, &["__text"])),
        "NN NN",
        Plain,
    ),
    (
        "wrong_platform",
        "",
        Made(|sdk| {
            plain(match sdk {
                SdkTarget::Device => SdkTarget::Simulator,
                SdkTarget::Simulator => SdkTarget::Device,
            })
        }),
        "NY NY",
        Stricter("The catalogue verifies the ARM64 platform for the published SDK."),
    ),
    (
        "bundle_case",
        "",
        Edit(|_, manifest| {
            let path = &mut manifest["hosts"][0]["bundle_dir"];
            *path = path
                .as_str()
                .unwrap()
                .replace("Hello.app", "hello.app")
                .into();
        }),
        "NN NN",
        Plain,
    ),
    (
        "parent_case",
        "",
        Edit(|_, manifest| {
            let path = &mut manifest["hosts"][0]["bundle_dir"];
            *path = path.as_str().unwrap().replace("apple/", "Apple/").into();
        }),
        "NN NN",
        Plain,
    ),
    (
        "ledger_missing",
        "",
        Edit(|_, m| m["hosts"][0]["ledger_path"] = "apple/missing.json".into()),
        "NN NN",
        Plain,
    ),
    (
        "ledger_digest",
        "",
        Edit(|root, m| {
            let path = "apple/ledger.json";
            m["hosts"][0]["ledger_path"] = path.into();
            let stale = serde_json::json!({"executable_sha256": "0".repeat(64)});
            fs::write(root.join(path), stale.to_string()).unwrap();
        }),
        "NN NN",
        Plain,
    ),
    (
        "stale_digest",
        "",
        Edit(|_, m| m["hosts"][0]["executable_sha256"] = "0".repeat(64).into()),
        "NN NN",
        Plain,
    ),
    (
        "shared_digest",
        "",
        Edit(|root, m| {
            spare(root, m, None, "Hello");
            m["hosts"][1]["executable_sha256"] = "0".repeat(64).into();
        }),
        "NY NY",
        Stricter("The catalogue checks each digest even when two templates share the file."),
    ),
    (
        "ledger_shared",
        "",
        Edit(|r, m| ledger(r, m, 0, "ledger.json", "./ledger.json")),
        "YY YY",
        Plain,
    ),
    (
        "ledger_case",
        "",
        Edit(|r, m| ledger(r, m, 0, "ledger.json", "Ledger.json")),
        "NN NN",
        Plain,
    ),
    (
        "ledger_nfc",
        "",
        Edit(|r, m| ledger(r, m, 0, "le\u{301}dger.json", "lédger.json")),
        "NN NN",
        Plain,
    ),
    (
        "spare_ledger_case",
        "",
        Edit(|r, m| ledger(r, m, 1, "ledger.json", "Ledger.json")),
        "NY NY",
        Stricter("Only the catalogue checks the spare template’s ledger path."),
    ),
    (
        "spare_ledger_nfc",
        "",
        Edit(|r, m| ledger(r, m, 1, "le\u{301}dger.json", "lédger.json")),
        "NY NY",
        Stricter("Only the catalogue checks the spare template’s ledger path."),
    ),
    (
        "ledger_escape",
        "",
        Edit(|r, m| ledger(r, m, 0, "ledger.json", "../apple/ledger.json")),
        "NN NN",
        Plain,
    ),
    (
        "ledger_directory",
        "",
        Edit(|r, m| ledger(r, m, 0, "ledger.json", "spare")),
        "NN NN",
        Plain,
    ),
    (
        "exe_resources",
        "",
        Executable("Resources/bin/Hello", "bin/Hello"),
        "YY YY",
        Plain,
    ),
    (
        "single_separator",
        "",
        Executable("bin/Hello", "bin/Hello"),
        "YY YY",
        Plain,
    ),
    (
        "double_separator",
        "",
        Executable("bin//Hello", "bin/Hello"),
        "YY YY",
        Plain,
    ),
    (
        "exe_nfc",
        "",
        Executable("Héllo", "He\u{301}llo"),
        "YY YY",
        Plain,
    ),
    (
        "exe_overlay",
        "",
        Executable("à\u{20d2}", "a\u{20d2}\u{300}"),
        "YY YY",
        Plain,
    ),
    (
        "exe_nfd",
        "",
        Executable("He\u{301}llo", "He\u{301}llo"),
        "YY YY",
        Plain,
    ),
    (
        "slash",
        "",
        Edit(|_, manifest| manifest["hosts"][0]["executable_name"] = "Hello/".into()),
        "NN NN",
        Plain,
    ),
    (
        "slashdot",
        "",
        Edit(|_, manifest| manifest["hosts"][0]["executable_name"] = "Hello/.".into()),
        "NN NN",
        Plain,
    ),
    (
        "dotbundle",
        "",
        Edit(|_, manifest| prefix(manifest, "bundle_dir", "./")),
        "YY YY",
        Worked,
    ),
    (
        "dotexe",
        "",
        Edit(|_, manifest| prefix(manifest, "executable_name", "./")),
        "YY YY",
        Worked,
    ),
    (
        "escape",
        "",
        Edit(|_, manifest| prefix(manifest, "bundle_dir", "apple/../")),
        "NN NN",
        Plain,
    ),
    // Only a template's own entries follow its rule.
    (
        "sidecar",
        "@/notes.txt",
        Data(b"#!/bin/sh\nexit 0\n"),
        "YY YY",
        Worked,
    ),
    (
        "sidecar_mode",
        "@/README.txt",
        Runnable(b"handbook"),
        "YY YY",
        Worked,
    ),
    (
        "sidecar_profile",
        "@/embedded.mobileprovision",
        Data(b""),
        "YY YY",
        Plain,
    ),
    ("sidecar_code", "@/Tool", Made(plain), "YY YY", Plain),
    (
        "sidecar_signed",
        "@/Tool",
        Made(|sdk| executable(sdk, &["__text"], true)),
        "NY NY",
        Stricter("The catalogue publishes no signed code. The stamper reads only the template."),
    ),
    (
        "sidecar_signed_intel",
        "@/Tool",
        Made(|sdk| universal(executable(sdk, &[], true), &plain(sdk), true, true)),
        "NY NY",
        Stricter("The catalogue publishes no signed code in any slice of the pack."),
    ),
    (
        "sidecar_library",
        "@/libKit.dylib",
        Made(|sdk| {
            let dylib = library(sdk, &["__text"]);
            universal(dylib.clone(), &dylib, false, false)
        }),
        "YY YY",
        Plain,
    ),
    (
        "sidecar_seal",
        "@/_CodeSignature/CodeResources",
        Data(b"seal"),
        "NY NY",
        Stricter("The catalogue publishes no signature. The stamper reads only the template."),
    ),
    (
        "sibling",
        "@/Archive.app/doc.txt",
        Data(b"data"),
        "YY YY",
        Worked,
    ),
    ("main_empty", "", Data(b""), "NN NN", Plain),
    (
        "main_short",
        "",
        Made(|sdk| plain(sdk)[..12].to_vec()),
        "NN NN",
        Plain,
    ),
    (
        "two",
        "",
        Edit(|root, manifest| spare(root, manifest, Some("apple/spare/Spare.app"), "Hello")),
        "YY YY",
        Worked,
    ),
    (
        "spare_data",
        "",
        Edit(|root, manifest| {
            spare(root, manifest, Some("apple/spare/Spare.app"), "Hello");
            let frameworks = root.join("apple/spare/Spare.app/Frameworks");
            fs::create_dir_all(&frameworks).unwrap();
            fs::write(frameworks.join("note.txt"), "note").unwrap();
        }),
        "NY YY",
        Stricter("The catalogue checks every listed template. The stamper reads the selected one."),
    ),
    (
        "spare_code",
        "",
        Edit(|root, manifest| {
            spare(root, manifest, Some("apple/spare/Spare.app"), "Hello");
            let spare = root.join("apple/spare/Spare.app");
            fs::copy(spare.join("Hello"), spare.join("Extra")).unwrap();
        }),
        "NY NY",
        Stricter("The catalogue checks every listed template. The stamper reads the selected one."),
    ),
    (
        "overlap",
        "",
        Edit(|root, manifest| spare(root, manifest, None, "Hello")),
        "YY YY",
        Worked,
    ),
    // Each template refuses the other's executable as unlisted code.
    (
        "shared",
        "",
        Edit(|root, manifest| spare(root, manifest, None, "Spare")),
        "NN NN",
        Plain,
    ),
    // A module kit is an optional part of a development host. Even a
    // complete kit needs a template, as the module inventory test checks.
    (
        "nohosts",
        "",
        Edit(|_, manifest| drop(manifest.as_object_mut().unwrap().remove("hosts"))),
        "NN NN",
        Plain,
    ),
    (
        "emptyhosts",
        "",
        Edit(|_, manifest| manifest["hosts"] = Value::Array(Vec::new())),
        "NN NN",
        Plain,
    ),
];

fn write(path: &Path, bytes: &[u8], mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn build(root: &Path, sdk: SdkTarget, place: &str, input: &Input) {
    let mut manifest = HostPackManifest::default_for(sdk);
    let host = &mut manifest.hosts[0];
    let bundle = root.join(&host.bundle_dir);
    let made = match input {
        Data(bytes) | Runnable(bytes) => Some(bytes.to_vec()),
        Made(make) => Some(make(sdk)),
        _ => None,
    };
    let main = made.clone().filter(|_| place.is_empty());
    let main = main.unwrap_or_else(|| plain(sdk));
    if let Executable(listed, _) = input {
        host.executable_name = listed.to_string();
    }
    write(&bundle.join(&host.executable_name), &main, 0o755);
    host.executable_sha256 = sha256_hex(&main);
    host.host_bytes = main.len() as u64;
    let path = match place.strip_prefix("@/") {
        Some(beside) => bundle.with_file_name(beside),
        None => bundle.join(place),
    };
    match (input, made) {
        (Directory, _) => fs::create_dir_all(&path).unwrap(),
        (Executable(..), _) if !place.is_empty() => write(&path, b"data", 0o644),
        #[cfg(unix)]
        (Link, _) => std::os::unix::fs::symlink("Hello", &path).unwrap(),
        (Runnable(_), Some(bytes)) if !place.is_empty() => write(&path, &bytes, 0o751),
        (_, Some(bytes)) if !place.is_empty() => write(&path, &bytes, 0o644),
        _ => {}
    }
    let mut manifest = serde_json::to_value(&manifest).unwrap();
    if let Edit(edit) = input {
        edit(root, &mut manifest);
    }
    write(
        &root.join(HOST_MANIFEST_REL_PATH),
        manifest.to_string().as_bytes(),
        0o644,
    );
}

/// Checks the rows `include` names on both SDKs and returns how many it named.
pub fn check(include: impl Fn(&str) -> bool) -> usize {
    let app = TempDir::new().unwrap();
    let source = "component Hello:\n  view:\n    text \"Hello world\"\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    let identity = r#"{"name":"Hello","app":{"id":"com.exact.hello","name":"Hello"}}"#;
    fs::write(app.path().join("app.json"), identity).unwrap();
    let mut wrong = Vec::new();
    let mut rows = 0;
    // The first pair decomposes to 255 UTF-8 bytes. The last byte in each
    // longer input distinguishes the byte limit from the UTF-16 limit.
    let nfc = "Å".repeat(85);
    let nfd = "A\u{30a}".repeat(85);
    let over = format!("{nfc}a");
    let full = format!("{}a", "Å".repeat(127));
    let todhri = "\u{105c9}".repeat(60);
    let leaf = "a".repeat(248);
    let parent = "b".repeat(255);
    #[cfg(target_os = "macos")]
    let angstrom = "\u{212b}".repeat(128);
    #[cfg(target_os = "macos")]
    let ring = "Å".repeat(128);
    #[cfg(target_os = "macos")]
    let long_nfd = format!("{nfd}a");
    let boundaries: &[(&str, &str, Input, &str, Mark)] = &[
        ("todhri", "", Executable(&todhri, &todhri), "YY YY", Worked),
        ("leaf_limit", "", Executable(&leaf, &leaf), "YY YY", Worked),
        (
            "leaf_over",
            "",
            Executable(&format!("{leaf}a"), ""),
            "NN NN",
            Plain,
        ),
        ("leaf_nfd_limit", "", Executable(&nfc, &nfd), "YY YY", Plain),
        ("leaf_nfd_over", "", Executable(&over, ""), "NN NN", Plain),
        ("leaf_nfc_limit", "", Executable(&full, ""), "NN NN", Plain),
        (
            "parent_limit",
            "",
            Executable(&format!("{parent}/H"), &format!("{parent}/H")),
            "YY YY",
            Worked,
        ),
        (
            "parent_nfd_limit",
            &format!("{nfc}/data"),
            Executable(&format!("{nfc}/H"), &format!("{nfd}/H")),
            "YY YY",
            Plain,
        ),
        (
            "parent_nfd_over",
            "",
            Executable(&format!("{over}/H"), ""),
            "NN NN",
            Plain,
        ),
        (
            "parent_nfc_limit",
            "",
            Executable(&format!("{full}/H"), ""),
            "NN NN",
            Plain,
        ),
        (
            "resource_nfd_limit",
            &format!("Resources/{nfd}/{nfd}"),
            Data(b"data"),
            "YY YY",
            Plain,
        ),
        (
            "resource_nfc_limit",
            &format!("Resources/{full}/{full}"),
            Data(b"data"),
            "YY YY",
            Plain,
        ),
        (
            "mixed_exclusions",
            "",
            Executable("Å/éÅ", "Å/e\u{301}Å"),
            "YY YY",
            Plain,
        ),
        // Only a volume that accepts components over 255 UTF-8 bytes can hold these inputs.
        #[cfg(target_os = "macos")]
        (
            "angstrom",
            "",
            Executable(&angstrom, &angstrom),
            "YY YY",
            Worked,
        ),
        #[cfg(target_os = "macos")]
        (
            "long_nfd",
            "",
            Executable(&long_nfd, &long_nfd),
            "YY YY",
            Worked,
        ),
        #[cfg(target_os = "macos")]
        ("ring", "", Executable(&ring, ""), "NN NN", Plain),
        #[cfg(target_os = "macos")]
        (
            "parent_ring",
            "",
            Executable(&format!("{ring}/H"), ""),
            "NN NN",
            Plain,
        ),
        #[cfg(target_os = "macos")]
        (
            "resource_ring",
            &format!("Resources/{ring}/{ring}"),
            Data(b"data"),
            "YY YY",
            Plain,
        ),
    ];
    for (name, place, input, answers, mark) in ROWS.iter().chain(boundaries) {
        if !include(name) {
            continue;
        }
        rows += 1;
        if matches!(input, Runnable(_) | Link) && !cfg!(unix) {
            continue;
        }
        let agree = answers.split(' ').all(|pair| pair == "YY" || pair == "NN");
        let stricter = match mark {
            Stricter(reason) => Some(reason),
            _ => None,
        };
        assert!(!answers.contains("YN"), "{name}: {answers}");
        assert_eq!(agree, stricter.is_none(), "{name}: {answers} {stricter:?}");
        assert!(!matches!(mark, Worked) || *answers == "YY YY", "{name}");
        for (sdk, part, expected) in [
            (SdkTarget::Device, Component::IosDevHost, &answers[..2]),
            (SdkTarget::Simulator, Component::IosSimHost, &answers[3..]),
        ] {
            let work = TempDir::new().unwrap();
            let (pack, out) = (work.path().join("pack"), work.path().join("out"));
            build(&pack, sdk, place, input);
            let verify = || verify_directory(part, &pack, sdk.artifact_target(), true);
            let packed = verify();
            let request = StampRequest {
                app_dir: app.path(),
                out_dir: &out,
                host_pack_dir: &pack,
                sdk,
                host_target: Target::LinuxX64,
                host_env: HostEnvironment::default(),
                expected_commit: None,
                allow_unpinned_host_pack: false,
                bundle_id_override: None,
                version_override: None,
                build_number_override: None,
                part_pin: None,
            };
            let stamped = stamp(&request, |_| {});
            let actual: String = [packed.is_ok(), stamped.is_ok()]
                .map(|accepted| if accepted { 'Y' } else { 'N' })
                .into_iter()
                .collect();
            if actual != expected {
                let stamped = stamped.as_ref().err();
                wrong.push(format!(
                    "{name} {sdk:?}: {actual}, not {expected}: {packed:?} {stamped:?}"
                ));
                continue;
            }
            let bundle = out.join("Hello.app");
            if let Err(refusal) = &stamped {
                assert!(!bundle.exists(), "{name}: {refusal}");
            } else if matches!(input, Clean) {
                // A template directory may not take the name of a file the stamper wrote.
                for entry in fs::read_dir(&bundle).unwrap() {
                    let written = entry.unwrap().file_name();
                    let free = ios_template_entry(Path::new(&written), true, false);
                    assert_eq!(free, written == "Hello", "{written:?}");
                }
            }
            if let Ok(result) = &stamped {
                if let Executable(_, output) = input {
                    let plist = fs::read_to_string(bundle.join("Info.plist")).unwrap();
                    let entry = format!("<key>CFBundleExecutable</key><string>{output}</string>");
                    // The ledger records the directory spelling even on a folding volume.
                    if !place.is_empty() {
                        let sibling = Path::new(output).with_file_name("data");
                        let key = format!("resource:{}", sibling.display());
                        if result.product.ledger.get(&key) != Some(&4) {
                            wrong.push(format!("{name} {sdk:?}: missing {key}"));
                        }
                    }
                    if !plist.contains(&entry)
                        || result.product.executable.as_os_str() != bundle.join(output)
                        || fs::read(bundle.join(output)).unwrap() != plain(sdk)
                        || result
                            .product
                            .ledger
                            .contains_key(&format!("resource:{output}"))
                    {
                        wrong.push(format!(
                            "{name} {sdk:?}: expected one executable at {output}"
                        ));
                    }
                }
                if *place == "Resources" {
                    assert_eq!(fs::read(bundle.join(place)).unwrap(), b"file");
                }
                if let Some(flat) = place.strip_prefix("Resources/") {
                    if bundle.join("Resources").exists() {
                        wrong.push(format!("{name} {sdk:?}: Resources prevents ad hoc signing"));
                    } else if let Data(bytes) = input {
                        assert_eq!(fs::read(bundle.join(flat)).unwrap(), *bytes);
                        let key = format!("resource:{flat}");
                        assert_eq!(result.product.ledger[&key], bytes.len() as u64);
                    }
                }
            }
            if let Err(refusal) = packed {
                assert_eq!(refusal.code, "toolchain.payload-invalid", "{name}");
                let remedy = refusal.remedy.expect(name);
                if let Executable(listed, _) = input {
                    let limit = match *name {
                        "leaf_over" | "leaf_nfc_limit" | "ring" => "248 UTF-16",
                        "parent_ring" => "255 UTF-16",
                        _ => "255 UTF-8",
                    };
                    assert!(
                        refusal.reason.contains(&format!("Hello.app/{listed}:")),
                        "{name}: {}",
                        refusal.reason
                    );
                    assert!(remedy.contains(limit), "{name}: {remedy}");
                }
                match *name {
                    "ledger_missing" => assert!(
                        refusal.reason.starts_with("apple/missing.json:")
                            && remedy.contains("ledger_path")
                    ),
                    "ledger_digest" => assert!(
                        refusal.reason.starts_with("apple/ledger.json:")
                            && remedy.contains("byte counts")
                    ),
                    "stale_digest" | "shared_digest" => assert!(
                        refusal.reason.contains("Hello.app/Hello:")
                            && remedy.contains("executable_sha256")
                    ),
                    _ => {}
                }
                // A refusal that names an entry to remove admits the pack without it.
                if remedy.starts_with("remove this entry") {
                    let entry = pack.join(refusal.reason.split(": ").next().unwrap());
                    if entry.is_dir() {
                        fs::remove_dir_all(entry).unwrap();
                    } else {
                        fs::remove_file(entry).unwrap();
                    }
                    if let Err(again) = verify() {
                        wrong.push(format!("{name} {sdk:?}: the remedy leaves {again:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    rows
}
