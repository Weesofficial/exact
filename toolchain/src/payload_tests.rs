#[cfg(windows)]
#[path = "../tests/support/junction.rs"]
mod junction;
use crate::{
    install, install_parts, manifest_for, pack_component, pack_component_verified, payload,
    release::CommitRecord, verify_part, Component, Fetch, Pack, Part, Use,
};
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::{collections::BTreeMap, fs};

#[test]
fn installed_bytes_retry_interruptions_and_report_read_errors_before_mismatches() {
    use std::io::{self, ErrorKind, Read};

    struct FailOnce(Option<ErrorKind>);
    impl Read for FailOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.take().map_or(Ok(0), |kind| Err(kind.into()))
        }
    }

    let matches = |reader, expected: &[u8]| crate::matches_bytes(reader, expected, &mut [0; 2]);
    let interrupted = || FailOnce(Some(ErrorKind::Interrupted)).chain(&b"abc"[..]);
    assert!(matches(interrupted(), b"abc").unwrap());
    for wrong in [b"ab".as_slice(), b"abd", b"abcd"] {
        assert!(!matches(interrupted(), wrong).unwrap());
    }
    let unreadable = (&b"abc"[..]).chain(FailOnce(Some(ErrorKind::Other)));
    let err = crate::matches_bytes(unreadable, b"xyz", &mut [0; 2]).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Other);
}

#[test]
fn seeded_archive_limit_covers_tar_and_gzip_bytes() {
    let tar = [0; 1024];
    let limit = tar.len() as u64;
    let packed = crate::compress_archive(&tar, limit).unwrap();
    assert!(packed.len() < tar.len());
    assert_eq!(
        crate::compress_archive(&tar, limit - 1).unwrap_err().code,
        "toolchain.archive-size"
    );

    // For tiny inputs the gzip framing alone can put the output over the limit.
    let tiny = b"x";
    let size = crate::gzip(tiny).unwrap().len() as u64;
    assert!(crate::compress_archive(tiny, size).is_ok());
    assert_eq!(
        crate::compress_archive(tiny, size - 1).unwrap_err().code,
        "toolchain.archive-size"
    );
}

#[test]
fn seeded_windows_android_builder_requires_a_native_host_and_recipe() {
    let tmp = tempfile::tempdir().unwrap();
    let request = Pack {
        directory: tmp.path().join("stage"),
        origin: tmp.path().join("origin"),
        commit: "b".repeat(40),
        target: "x86_64-pc-windows-msvc".into(),
    };
    let stage = &request.directory;
    fs::create_dir_all(stage.join("dex")).unwrap();
    fs::write(stage.join("dex/classes.dex"), b"dex").unwrap();
    let pack = || pack_component_verified(&request, Component::AndroidBuilder, BTreeMap::new());
    assert!(pack().is_err());
    fs::write(stage.join("unsigned.apk"), b"recipe").unwrap();
    assert!(pack().is_err());
    fs::create_dir(stage.join("unstripped")).unwrap();
    let library = stage.join("unstripped/libexact_android.so");
    fs::write(
        &library,
        build_elf64(3, 183, 16384, true, &["libc.so"], None, None),
    )
    .unwrap();
    pack().unwrap();
    for name in ["counter", "card", "editor"] {
        let variant = stage.join(name);
        fs::create_dir_all(variant.join("unstripped")).unwrap();
        fs::copy(&library, variant.join("unstripped/libexact_android.so")).unwrap();
        fs::copy(stage.join("unsigned.apk"), variant.join("unsigned.apk")).unwrap();
        assert!(pack().is_err());
        fs::create_dir(variant.join("dex")).unwrap();
        fs::write(variant.join("dex/classes.dex"), b"dex").unwrap();
        pack().unwrap();
    }
    fs::write(library, b"invalid").unwrap();
    assert!(pack().is_err());
}

#[test]
fn seeded_windows_pack_requires_verified_exe_entries() {
    windows_pack("x86_64-pc-windows-msvc", 0x8664, 0xaa64);
    windows_pack("aarch64-pc-windows-msvc", 0xaa64, 0x8664);
}

fn windows_pack(target: &str, machine: u16, other: u16) {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path().join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    let request = Pack {
        directory: stage.clone(),
        origin: tmp.path().join("origin"),
        commit: "b".repeat(40),
        target: target.into(),
    };
    let mut pe = [0u8; 1024];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 64;
    pe[64..68].copy_from_slice(b"PE\0\0");
    pe[68..70].copy_from_slice(&machine.to_le_bytes());
    pe[70..72].copy_from_slice(&1u16.to_le_bytes()); // One section.
    pe[84..86].copy_from_slice(&112u16.to_le_bytes()); // PE32+ header without data directories.
    pe[86] = 2; // IMAGE_FILE_EXECUTABLE_IMAGE
    pe[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
    pe[104..108].copy_from_slice(&0x1000u32.to_le_bytes()); // Entry RVA.
    pe[200..205].copy_from_slice(b".text");
    pe[208..212].copy_from_slice(&512u32.to_le_bytes());
    pe[212..216].copy_from_slice(&0x1000u32.to_le_bytes());
    pe[216..220].copy_from_slice(&512u32.to_le_bytes());
    pe[220..224].copy_from_slice(&512u32.to_le_bytes());
    pe[236..240].copy_from_slice(&0x60000020u32.to_le_bytes());
    let mut dll = pe;
    dll[87] |= 0x20; // IMAGE_FILE_DLL
    dll[104..108].fill(0); // A resource DLL can have no entry point.
    for (component, entry) in [
        (Component::Core, "bin/exact.exe"),
        (Component::Javascript, "bin/bun.exe"),
        (Component::Typescript, "lib/tsc.exe"),
        (Component::ManagedRust, "rust/bin/rustc.exe"),
        (Component::WebBake, "libexec/exact-web-bake.exe"),
    ] {
        let pack = || pack_component_verified(&request, component, BTreeMap::new());
        let file = stage.join(entry);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file.with_file_name("runtime.dll"), dll).unwrap();
        fs::write(&file, pe).unwrap();
        if component == Component::Typescript {
            for name in ["lib/lib.es2020.d.ts", "lib/lib.dom.d.ts"] {
                fs::write(stage.join(name), "library").unwrap();
            }
            assert_eq!(pack().unwrap_err().code, "toolchain.manifest-mismatch");
            let bundler = stage.join("bin/esbuild.exe");
            fs::create_dir_all(bundler.parent().unwrap()).unwrap();
            fs::write(&bundler, dll).unwrap();
            assert_eq!(pack().unwrap_err().code, "toolchain.payload-invalid");
            fs::write(bundler, pe).unwrap();
        }
        if component == Component::ManagedRust {
            for command in [
                file.with_file_name("cargo.exe"),
                stage.join(format!("rust/lib/rustlib/{target}/bin/rust-lld.exe")),
            ] {
                fs::create_dir_all(command.parent().unwrap()).unwrap();
                fs::write(&command, dll).unwrap();
                assert_eq!(pack().unwrap_err().code, "toolchain.payload-invalid");
                fs::write(&command, pe).unwrap();
            }
        }
        if component == Component::WebBake {
            assert_eq!(pack().unwrap_err().code, "toolchain.manifest-mismatch");
            let plan = stage.join("lib/wasm32-unknown-unknown/libexact_plan.rlib");
            fs::create_dir_all(plan.parent().unwrap()).unwrap();
            fs::write(plan, b"target library").unwrap();
        }
        if matches!(component, Component::Core | Component::Javascript) {
            let runtime = file.with_file_name("runtime.dll");
            let mut wrong = dll;
            wrong[68..70].copy_from_slice(&other.to_le_bytes());
            fs::write(&runtime, wrong).unwrap();
            assert_eq!(pack().unwrap_err().code, "toolchain.payload-invalid");
            fs::write(runtime, dll).unwrap();
        }
        let packed = pack().expect("Windows pack");
        let archive = fs::read(request.origin.join(format!("{}.tar.gz", packed.hash))).unwrap();
        let (manifest, _) = crate::unpack(&archive, &packed.hash, &request.target).unwrap();
        assert!(manifest.files[entry].executable);
        for alias in [
            "Bin/EXACT-shadow.exe",
            "manifest.JSON",
            "aux.txt",
            "dir./bad",
            "BIN",
            &entry.to_uppercase(),
        ] {
            let mut seeded = manifest.clone();
            seeded
                .files
                .insert(alias.into(), manifest.files[entry].clone());
            assert_eq!(
                crate::validate_manifest_structure(&seeded)
                    .unwrap_err()
                    .code,
                "toolchain.unsafe-path",
                "{alias}"
            );
        }
        for invalid in [&dll[..], &pe[..88], &pe[..511]] {
            fs::write(&file, invalid).unwrap();
            assert_eq!(pack().unwrap_err().code, "toolchain.payload-invalid");
        }
        for (at, word) in [(68, other), (86, 0), (88, 0x10b), (104, 0), (196, 1)] {
            let mut wrong = pe;
            wrong[at..at + 2].copy_from_slice(&word.to_le_bytes());
            fs::write(&file, wrong).unwrap();
            assert_eq!(
                pack().unwrap_err().code,
                "toolchain.payload-invalid",
                "{at}"
            );
        }
        fs::write(&file, b"not PE").unwrap();
        assert_eq!(pack().unwrap_err().code, "toolchain.payload-invalid");
        assert_eq!(
            pack_component(&request, component, BTreeMap::new())
                .unwrap_err()
                .code,
            "toolchain.payload-invalid"
        );
        fs::remove_file(file).unwrap();
    }
}

fn build_elf64(
    e_type: u16,
    e_machine: u16,
    load_align: u64,
    include_dynamic: bool,
    needed: &[&str],
    rpath: Option<&str>,
    runpath: Option<&str>,
) -> Vec<u8> {
    let mut strtab = vec![0u8];
    let mut push_str = |s: &str| -> u64 {
        let off = strtab.len() as u64;
        strtab.extend_from_slice(s.as_bytes());
        strtab.push(0);
        off
    };
    let mut dyn_entries: Vec<(i64, u64)> = Vec::new();
    for lib in needed {
        dyn_entries.push((1, push_str(lib)));
    }
    if let Some(rp) = rpath {
        dyn_entries.push((15, push_str(rp)));
    }
    if let Some(rp) = runpath {
        dyn_entries.push((29, push_str(rp)));
    }
    let phnum: u16 = if include_dynamic { 2 } else { 1 };
    let phoff: u64 = 64;
    let ph_end = phoff + u64::from(phnum) * 56;
    let strtab_off = (ph_end + 15) & !15;
    if include_dynamic {
        dyn_entries.push((5, strtab_off));
        dyn_entries.push((10, strtab.len() as u64));
        dyn_entries.push((0, 0));
    }
    let dyn_off = ((strtab_off + strtab.len() as u64) + 15) & !15;
    let dyn_size = (dyn_entries.len() * 16) as u64;
    let total_len = (dyn_off + dyn_size) as usize;
    let mut out = vec![0u8; total_len];
    out[0..4].copy_from_slice(b"\x7fELF");
    out[4] = 2; // ELF64
    out[5] = 1; // LE
    out[6] = 1; // EV_CURRENT
    out[16..18].copy_from_slice(&e_type.to_le_bytes());
    out[18..20].copy_from_slice(&e_machine.to_le_bytes());
    out[20..24].copy_from_slice(&1u32.to_le_bytes());
    out[32..40].copy_from_slice(&phoff.to_le_bytes());
    out[52..54].copy_from_slice(&64u16.to_le_bytes());
    out[54..56].copy_from_slice(&56u16.to_le_bytes());
    out[56..58].copy_from_slice(&phnum.to_le_bytes());

    // PT_LOAD covering the entire file at vaddr 0 == offset 0.
    let p0 = phoff as usize;
    out[p0..p0 + 4].copy_from_slice(&1u32.to_le_bytes());
    out[p0 + 4..p0 + 8].copy_from_slice(&5u32.to_le_bytes());
    out[p0 + 8..p0 + 16].copy_from_slice(&0u64.to_le_bytes());
    out[p0 + 16..p0 + 24].copy_from_slice(&0u64.to_le_bytes());
    out[p0 + 24..p0 + 32].copy_from_slice(&0u64.to_le_bytes());
    out[p0 + 32..p0 + 40].copy_from_slice(&(total_len as u64).to_le_bytes());
    out[p0 + 40..p0 + 48].copy_from_slice(&(total_len as u64).to_le_bytes());
    out[p0 + 48..p0 + 56].copy_from_slice(&load_align.to_le_bytes());

    if include_dynamic {
        let p1 = p0 + 56;
        out[p1..p1 + 4].copy_from_slice(&2u32.to_le_bytes());
        out[p1 + 4..p1 + 8].copy_from_slice(&6u32.to_le_bytes());
        out[p1 + 8..p1 + 16].copy_from_slice(&dyn_off.to_le_bytes());
        out[p1 + 16..p1 + 24].copy_from_slice(&dyn_off.to_le_bytes());
        out[p1 + 24..p1 + 32].copy_from_slice(&dyn_off.to_le_bytes());
        out[p1 + 32..p1 + 40].copy_from_slice(&dyn_size.to_le_bytes());
        out[p1 + 40..p1 + 48].copy_from_slice(&dyn_size.to_le_bytes());
        out[p1 + 48..p1 + 56].copy_from_slice(&8u64.to_le_bytes());
    }
    out[strtab_off as usize..strtab_off as usize + strtab.len()].copy_from_slice(&strtab);
    for (i, (tag, val)) in dyn_entries.iter().enumerate() {
        let at = dyn_off as usize + i * 16;
        out[at..at + 8].copy_from_slice(&tag.to_le_bytes());
        out[at + 8..at + 16].copy_from_slice(&val.to_le_bytes());
    }
    out
}

fn build_macho64_with_sig(
    cputype: u32,
    build_platform: Option<u32>,
    code_signature: bool,
) -> Vec<u8> {
    let mut cmds: Vec<Vec<u8>> = Vec::new();
    if let Some(platform) = build_platform {
        let mut cmd = vec![0u8; 24];
        cmd[0..4].copy_from_slice(&0x32u32.to_le_bytes()); // LC_BUILD_VERSION
        cmd[4..8].copy_from_slice(&24u32.to_le_bytes());
        cmd[8..12].copy_from_slice(&platform.to_le_bytes());
        cmds.push(cmd);
    }
    if code_signature {
        let mut cmd = vec![0u8; 16];
        cmd[0..4].copy_from_slice(&0x1Du32.to_le_bytes()); // LC_CODE_SIGNATURE
        cmd[4..8].copy_from_slice(&16u32.to_le_bytes());
        cmds.push(cmd);
    }
    let ncmds = cmds.len() as u32;
    let sizeofcmds: u32 = cmds.iter().map(|c| c.len() as u32).sum();
    let mut out = vec![0u8; 32 + sizeofcmds as usize];
    out[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes()); // CFFA EDFE on disk
    out[4..8].copy_from_slice(&cputype.to_le_bytes());
    out[12..16].copy_from_slice(&2u32.to_le_bytes()); // MH_EXECUTE
    out[16..20].copy_from_slice(&ncmds.to_le_bytes());
    out[20..24].copy_from_slice(&sizeofcmds.to_le_bytes());
    let mut pos = 32;
    for cmd in cmds {
        out[pos..pos + cmd.len()].copy_from_slice(&cmd);
        pos += cmd.len();
    }
    out
}

fn build_macho64(cputype: u32, build_platform: Option<u32>) -> Vec<u8> {
    build_macho64_with_sig(cputype, build_platform, false)
}

fn build_bsd_archive(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::from(&b"!<arch>\n"[..]);
    for (name, body) in members {
        let mut header = [b' '; 60];
        let mut payload = Vec::new();
        if name.len() > 16 || name.contains(' ') {
            let mut ext = name.as_bytes().to_vec();
            while ext.len() % 4 != 0 {
                ext.push(0);
            }
            let tag = format!("#1/{}", ext.len());
            header[..tag.len()].copy_from_slice(tag.as_bytes());
            payload.extend_from_slice(&ext);
            payload.extend_from_slice(body);
        } else {
            header[..name.len()].copy_from_slice(name.as_bytes());
            payload.extend_from_slice(body);
        }
        let size_s = format!("{}", payload.len());
        header[48..48 + size_s.len()].copy_from_slice(size_s.as_bytes());
        header[58..60].copy_from_slice(b"`\n");
        out.extend_from_slice(&header);
        out.extend_from_slice(&payload);
        if payload.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

#[test]
fn seeded_android_so_4k_alignment_and_missing_dynamic_refused() {
    let good = build_elf64(
        3,
        183,
        16_384,
        true,
        &["libc.so", "libnativewindow.so"],
        None,
        None,
    );
    payload::verify_android_so(&good, "libexact.so").expect("valid 16 KiB Android .so");

    let align_4k = build_elf64(3, 183, 4_096, true, &["libc.so"], None, None);
    let err = payload::verify_android_so(&align_4k, "libexact.so")
        .expect_err("4 KiB PT_LOAD alignment must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
    assert!(err.remedy.as_deref().is_some_and(|r| r.contains("16384")));

    let no_dyn = build_elf64(3, 183, 16_384, false, &[], None, None);
    let err = payload::verify_android_so(&no_dyn, "libexact.so")
        .expect_err("missing PT_DYNAMIC must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
    assert!(err.remedy.is_some());
}

#[test]
fn seeded_android_so_disallowed_needed_and_rpath_refused() {
    let bad_lib = build_elf64(3, 183, 16_384, true, &["libc.so", "libfoo.so"], None, None);
    let err = payload::verify_android_so(&bad_lib, "libexact.so")
        .expect_err("disallowed DT_NEEDED must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
    assert!(err.reason.contains("libfoo.so"));

    let with_runpath = build_elf64(3, 183, 16_384, true, &["libc.so"], None, Some("$ORIGIN"));
    let err = payload::verify_android_so(&with_runpath, "libexact.so")
        .expect_err("Android DT_RUNPATH must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");

    let with_rpath = build_elf64(3, 183, 16_384, true, &["libc.so"], Some("/usr/lib"), None);
    let err = payload::verify_android_so(&with_rpath, "libexact.so")
        .expect_err("Android DT_RPATH must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
}

#[test]
fn seeded_ios_archive_bsd_extended_names_and_platform_spoofing() {
    let ios_obj = build_macho64(0x0100_000C, Some(2));
    let ar = build_bsd_archive(&[
        ("__.SYMDEF SORTED", &[0u8; 8]),
        ("very_long_rust_codegen_unit.rcgu.o", &ios_obj),
    ]);
    payload::verify_ios_binary(&ar, "libexact.a", true).expect("valid iOS ARM64 archive");

    // Mutate to x86_64 -> refused.
    let x86_obj = build_macho64(0x0100_0007, Some(2));
    let bad_arch = build_bsd_archive(&[("unit.o", &x86_obj)]);
    let err = payload::verify_ios_binary(&bad_arch, "libexact.a", true)
        .expect_err("x86_64 archive must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");

    // Mutate to PLATFORM_MACOS (1) -> refused.
    let mac_obj = build_macho64(0x0100_000C, Some(1));
    let err = payload::verify_ios_binary(&mac_obj, "libexact.o", false)
        .expect_err("macOS platform must be refused in ios-arm64");
    assert_eq!(err.code, "toolchain.payload-invalid");

    // Mutate to PLATFORM_IOSSIMULATOR (7) -> refused.
    let sim_obj = build_macho64(0x0100_000C, Some(7));
    let err = payload::verify_ios_binary(&sim_obj, "libexact.o", false)
        .expect_err("iOS Simulator platform must be refused in ios-arm64");
    assert_eq!(err.code, "toolchain.payload-invalid");

    // Java class file magic 0xCAFEBABE collision -> refused.
    let mut java_class = vec![0u8; 64];
    java_class[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    java_class[4..8].copy_from_slice(&0x0000_003Du32.to_be_bytes()); // Java 17 version
    let err = payload::verify_ios_binary(&java_class, "fake.dylib", false)
        .expect_err("Java class magic collision must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
}

#[test]
fn seeded_linux_cli_rpath_and_host_runpath_refused() {
    let ok = build_elf64(
        3,
        62,
        4_096,
        true,
        &["libc.so.6"],
        None,
        Some("$ORIGIN/../lib:/usr/lib"),
    );
    payload::verify_host_executable(&ok, "x86_64-unknown-linux-gnu", "bin/exact")
        .expect("$ORIGIN and /usr/lib RUNPATH allowed");

    let host_rp = build_elf64(
        3,
        62,
        4_096,
        true,
        &["libc.so.6"],
        None,
        Some("/tmp/build/target/release"),
    );
    let err = payload::verify_host_executable(&host_rp, "x86_64-unknown-linux-gnu", "bin/exact")
        .expect_err("host build DT_RUNPATH must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
    assert!(err.remedy.is_some());

    let rpath = build_elf64(3, 62, 4_096, true, &["libc.so.6"], Some("$ORIGIN"), None);
    let err = payload::verify_host_executable(&rpath, "x86_64-unknown-linux-gnu", "bin/exact")
        .expect_err("deprecated DT_RPATH must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
}

fn assert_invalid_mobile_payload(req: &Pack, component: Component) {
    let err = payload::verify_directory(component, &req.directory, &req.target, true).unwrap_err();
    assert_eq!(err.code, "toolchain.payload-invalid");
    let err = pack_component(req, component, BTreeMap::new()).unwrap_err();
    let expected = if cfg!(windows) {
        "toolchain.unsupported-host"
    } else {
        "toolchain.payload-invalid"
    };
    assert_eq!(err.code, expected);
    assert!(!req.origin.exists());
}

#[test]
fn seeded_pack_component_refuses_corrupt_mobile_payload_and_symlinks() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let stage = tmp.path().join("android");
    let origin = tmp.path().join("origin");
    fs::create_dir_all(stage.join("android")).unwrap();
    fs::write(stage.join("android/manifest.json"), "{}\n").unwrap();
    let bad_so = build_elf64(3, 183, 4_096, true, &["libc.so"], None, None);
    fs::write(stage.join("libexact.so"), &bad_so).unwrap();

    // Packing AndroidHost with a developer-host target instead of aarch64-linux-android fails closed.
    let bad_target_req = Pack {
        directory: stage.clone(),
        commit: "a".repeat(40),
        target: "aarch64-apple-darwin".into(),
        origin: origin.clone(),
    };
    let err = pack_component(&bad_target_req, Component::AndroidHost, BTreeMap::new())
        .expect_err("AndroidHost must refuse non-android target");
    assert_eq!(err.code, "toolchain.manifest-mismatch");

    let req = Pack {
        directory: stage.clone(),
        commit: "a".repeat(40),
        target: "aarch64-linux-android".into(),
        origin: origin.clone(),
    };
    let verify = || payload::verify_directory(Component::AndroidHost, &stage, &req.target, true);
    assert_invalid_mobile_payload(&req, Component::AndroidHost);

    let good_so = build_elf64(3, 183, 16_384, true, &["libc.so"], None, None);
    fs::write(stage.join("libexact.so"), &good_so).unwrap();
    verify().expect("valid Android payload");
    #[cfg(unix)]
    {
        let packed = pack_component(&req, Component::AndroidHost, BTreeMap::new()).unwrap();
        assert!(origin.join(format!("{}.tar.gz", packed.hash)).is_file());
        symlink(stage.join("libexact.so"), stage.join("alias.so")).unwrap();
        let err = pack_component(&req, Component::AndroidHost, BTreeMap::new()).unwrap_err();
        assert_eq!(err.code, "toolchain.unsafe-path");
    }
    #[cfg(windows)]
    {
        let err = pack_component(&req, Component::AndroidHost, BTreeMap::new()).unwrap_err();
        assert_eq!(err.code, "toolchain.unsupported-host");
        junction::create(&stage, "android");
    }
    assert_eq!(verify().unwrap_err().code, "toolchain.payload-invalid");

    let core_stage = tmp.path().join("core");
    let entry = crate::component_entry(Component::Core, crate::TARGET);
    fs::create_dir_all(core_stage.join("bin")).unwrap();
    fs::write(core_stage.join(entry), b"#!/bin/sh\nexit 0\n").unwrap();
    let core_req = Pack {
        directory: core_stage,
        commit: "b".repeat(40),
        target: crate::TARGET.into(),
        origin: tmp.path().join("core-origin"),
    };
    let err = pack_component_verified(&core_req, Component::Core, BTreeMap::new())
        .expect_err("pack_component_verified must refuse shell script in bin/exact");
    assert_eq!(err.code, "toolchain.payload-invalid");
}

#[test]
fn seeded_elf64_parity_with_android_tool() {
    // Mirrors android/tool/src/verify.rs's 16 KiB PT_LOAD contract (P11):
    // valid 16 KiB passes; misaligned offset%align != vaddr%align and <16 KiB fail.
    let good = build_elf64(3, 183, 16_384, true, &["libc.so"], None, None);
    payload::verify_android_so(&good, "libhello.so").expect("valid ELF64");

    let mut bad_mod = good.clone();
    // Mutate PT_LOAD p_vaddr from 0 to 4096 while p_offset remains 0 (breaks p_offset%align == p_vaddr%align).
    bad_mod[64 + 16..64 + 24].copy_from_slice(&4096u64.to_le_bytes());
    let err = payload::verify_android_so(&bad_mod, "libhello.so")
        .expect_err("misaligned vaddr/offset modulo p_align must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");

    // Non-power-of-two alignment (24576 >= 16384) must also be refused.
    let non_pow2 = build_elf64(3, 183, 24_576, true, &["libc.so"], None, None);
    let err = payload::verify_android_so(&non_pow2, "libhello.so")
        .expect_err("non-power-of-two alignment must be refused");
    assert_eq!(err.code, "toolchain.payload-invalid");
}

#[test]
fn seeded_ios_templates_admit_only_their_own_executables() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let first = "apple/a/One.app";
    let second = "apple/z/Two.app";
    let binary = build_macho64(0x0100_000C, Some(2));
    for bundle in [first, second] {
        fs::create_dir_all(root.join(bundle)).unwrap();
        fs::write(root.join(bundle).join("Engine"), &binary).unwrap();
    }
    let manifest = |other: &str| {
        let record = serde_json::json!({"hosts": [
            {"bundle_dir":first, "executable_name":"Engine", "executable_sha256":crate::digest(&binary)},
            {"bundle_dir":other, "executable_name":"Engine", "executable_sha256":crate::digest(&binary)}
        ]});
        fs::write(root.join("apple/manifest.json"), record.to_string()).unwrap();
    };
    let verify =
        || payload::verify_directory(Component::IosDevHost, root, "aarch64-apple-ios", true);
    manifest(second);
    verify().unwrap();
    let hidden = root.join(second).join("Two");
    fs::write(&hidden, &binary).unwrap();
    assert!(verify().unwrap_err().reason.contains("Two.app/Two"));
    fs::remove_file(hidden).unwrap();
    fs::remove_file(root.join(second).join("Engine")).unwrap();
    verify().expect_err("one template cannot supply the other's executable");
    // A second name for a template adds no code. The stamper drops a leading `./`.
    manifest("./apple/a/One.app");
    verify().unwrap();
    // A device build signs every entry of `Frameworks`. The stamper writes `Info.plist`.
    for entry in ["Frameworks/note.txt", "Info.plist/note.txt"] {
        let parent = root.join(first).join(entry).with_file_name("");
        fs::create_dir_all(&parent).unwrap();
        fs::write(parent.join("note.txt"), "note").unwrap();
        let refusal = verify().unwrap_err();
        assert!(refusal.remedy.unwrap().starts_with("remove"), "{entry}");
        fs::remove_dir_all(parent).unwrap();
    }
    // Beside the templates a script is no fault. Signed code and a signature are.
    fs::write(root.join("apple/a/run.sh"), "#!/bin/sh\n").unwrap();
    verify().unwrap();
    let signed = build_macho64_with_sig(0x0100_000C, Some(2), true);
    fs::write(root.join("apple/a/Tool"), signed).unwrap();
    assert!(verify().unwrap_err().reason.contains("LC_CODE_SIGNATURE"));
    fs::rename(
        root.join("apple/a/Tool"),
        root.join("apple/a/_CodeSignature"),
    )
    .unwrap();
    assert!(verify().unwrap_err().reason.contains("a/_CodeSignature"));
    fs::write(root.join("apple/manifest.json"), r#"{"hosts":[]}"#).unwrap();
    let refusal = verify().unwrap_err();
    assert!(refusal.reason.contains("no host template"), "{refusal:?}");
    assert!(refusal.remedy.unwrap().contains("under hosts"));
}

#[test]
fn seeded_ios_dev_and_sim_hosts_enforce_platform_unsigned_and_cross_host_install() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let origin = tmp.path().join("origin");
    let cache = tmp.path().join("cache");
    let app = tmp.path().join("app");
    fs::create_dir_all(&app).unwrap();
    let commit = "c".repeat(40);

    let ios_unsigned = build_macho64_with_sig(0x0100_000C, Some(2), false);
    let sim_unsigned = build_macho64_with_sig(0x0100_000C, Some(7), false);
    let ios_signed = build_macho64_with_sig(0x0100_000C, Some(2), true);
    let sim_signed = build_macho64_with_sig(0x0100_000C, Some(7), true);
    let missing_bv = build_macho64_with_sig(0x0100_000C, None, false);

    // Seeded Mach-O refusals: missing LC_BUILD_VERSION, wrong platform, and LC_CODE_SIGNATURE.
    for (label, bytes, sim) in [
        ("sim binary in ios-dev-host", &sim_unsigned, false),
        ("device binary in ios-sim-host", &ios_unsigned, true),
        (
            "missing LC_BUILD_VERSION in device host",
            &missing_bv,
            false,
        ),
        ("missing LC_BUILD_VERSION in sim host", &missing_bv, true),
        ("LC_CODE_SIGNATURE in device host", &ios_signed, false),
        ("LC_CODE_SIGNATURE in sim host", &sim_signed, true),
    ] {
        let err =
            payload::verify_ios_unsigned_binary(bytes, "Hello.app/Hello", sim).expect_err(label);
        assert_eq!(err.code, "toolchain.payload-invalid", "{label}");
    }

    // Stage valid ios-dev-host and ios-sim-host directories.
    let dev_stage = tmp.path().join("ios-dev-stage");
    fs::create_dir_all(dev_stage.join("apple/dev-device/App.app")).unwrap();
    fs::write(
        dev_stage.join("apple/manifest.json"),
        serde_json::json!({"schema_version":1,"hosts":[{
            "bundle_dir":"apple/dev-device/App.app", "executable_name":"App",
            "executable_sha256":crate::digest(&ios_unsigned),
        }]})
        .to_string(),
    )
    .unwrap();
    fs::write(dev_stage.join("apple/dev-device/ledger.json"), "{}\n").unwrap();
    fs::write(
        dev_stage.join("apple/dev-device/App.app/PkgInfo"),
        "APPL????",
    )
    .unwrap();
    fs::write(
        dev_stage.join("apple/dev-device/App.app/App"),
        &ios_unsigned,
    )
    .unwrap();

    // Seeded _CodeSignature refusal.
    fs::create_dir_all(dev_stage.join("apple/dev-device/App.app/_CodeSignature")).unwrap();
    fs::write(
        dev_stage.join("apple/dev-device/App.app/_CodeSignature/CodeResources"),
        "<plist/>",
    )
    .unwrap();
    let bad_dev_req = Pack {
        directory: dev_stage.clone(),
        commit: commit.clone(),
        target: "aarch64-apple-ios".into(),
        origin: origin.clone(),
    };
    let verify =
        || payload::verify_directory(Component::IosDevHost, &dev_stage, &bad_dev_req.target, true);
    assert_invalid_mobile_payload(&bad_dev_req, Component::IosDevHost);
    fs::remove_dir_all(dev_stage.join("apple/dev-device/App.app/_CodeSignature")).unwrap();
    verify().expect("unsigned device host");

    // Seeded wrong target triple refusal.
    let wrong_target = Pack {
        target: "aarch64-linux-android".into(),
        ..bad_dev_req.clone()
    };
    let err = pack_component(&wrong_target, Component::IosDevHost, BTreeMap::new())
        .expect_err("wrong target triple must be refused");
    assert_eq!(err.code, "toolchain.manifest-mismatch");

    let sim_stage = tmp.path().join("ios-sim-stage");
    fs::create_dir_all(sim_stage.join("apple/dev-sim/App.app")).unwrap();
    fs::write(
        sim_stage.join("apple/manifest.json"),
        serde_json::json!({"schema_version":1,"hosts":[{
            "bundle_dir":"apple/dev-sim/App.app", "executable_name":"App",
            "executable_sha256":crate::digest(&sim_unsigned),
        }]})
        .to_string(),
    )
    .unwrap();
    fs::write(sim_stage.join("apple/dev-sim/App.app/App"), &sim_unsigned).unwrap();
    let sim_req = Pack {
        directory: sim_stage,
        commit: commit.clone(),
        target: "aarch64-apple-ios-sim".into(),
        origin: origin.clone(),
    };
    payload::verify_directory(
        Component::IosSimHost,
        &sim_req.directory,
        &sim_req.target,
        true,
    )
    .expect("unsigned simulator host");
    if cfg!(windows) {
        for (req, component) in [
            (&bad_dev_req, Component::IosDevHost),
            (&sim_req, Component::IosSimHost),
        ] {
            let err = pack_component(req, component, BTreeMap::new()).unwrap_err();
            assert_eq!(err.code, "toolchain.unsupported-host");
        }
        assert!(!origin.exists());
        return;
    }
    let dev_packed = pack_component(&bad_dev_req, Component::IosDevHost, BTreeMap::new()).unwrap();
    let sim_packed = pack_component(&sim_req, Component::IosSimHost, BTreeMap::new()).unwrap();

    // Pin both target-neutral parts inside a Linux x86_64 Core manifest and install on Linux.
    let core_stage = tmp.path().join("linux-core");
    fs::create_dir_all(core_stage.join("bin")).unwrap();
    fs::write(core_stage.join("bin/exact"), b"#!/bin/sh\nexit 0\n").unwrap();
    let mut parts = BTreeMap::new();
    parts.insert(
        "ios-dev-host".into(),
        Part {
            sha256: dev_packed.hash.clone(),
            archive_bytes: dev_packed.archive_bytes,
        },
    );
    parts.insert(
        "ios-sim-host".into(),
        Part {
            sha256: sim_packed.hash.clone(),
            archive_bytes: sim_packed.archive_bytes,
        },
    );
    let linux = "x86_64-unknown-linux-gnu";
    let core_packed = pack_component(
        &Pack {
            directory: core_stage,
            commit: commit.clone(),
            target: linux.into(),
            origin: origin.clone(),
        },
        Component::Core,
        parts,
    )
    .expect("Linux core pins macOS-built iOS dev/sim parts");

    // Verify full CommitRecord::verify_archives with cross-host part targets.
    let commit_json = serde_json::json!({
        "commit": commit,
        "target": linux,
        "hash": core_packed.hash,
        "archive_bytes": core_packed.archive_bytes,
        "parts": {
            "ios-dev-host": { "hash": dev_packed.hash, "archive_bytes": dev_packed.archive_bytes },
            "ios-sim-host": { "hash": sim_packed.hash, "archive_bytes": sim_packed.archive_bytes }
        }
    });
    let record = CommitRecord::parse(
        &serde_json::to_vec(&commit_json).unwrap(),
        &commit,
        Some(linux),
    )
    .expect("commit record parses");
    record
        .verify_archives(
            |hash, _| Ok(fs::read(origin.join(format!("{hash}.tar.gz"))).unwrap()),
            |_| Ok(()),
        )
        .expect("CommitRecord accepts cross-host ios-dev-host and ios-sim-host");

    // Install Core + lazy IosDeviceStamp on Linux without downloading ios-sim-host.
    let fetch = Fetch {
        hash: core_packed.hash.clone(),
        origin: origin.to_string_lossy().into_owned(),
        cache: cache.clone(),
        target: linux.into(),
    };
    let installed_core = install(&fetch, &app).expect("Linux core installs");
    let core_manifest = manifest_for(&installed_core.directory, linux).expect("core manifest");
    let installed_parts = install_parts(
        &fetch,
        &core_manifest,
        Use::IosDeviceStamp,
        &["ios-dev-host"],
        &app,
    )
    .expect("Linux installs macOS-built ios-dev-host lazily");
    assert!(installed_parts.contains_key("ios-dev-host"));
    assert!(
        !cache.join(&sim_packed.hash).exists(),
        "P9: IosDeviceStamp must not download ios-sim-host"
    );
    // verify_part on installed target-neutral part must succeed under Linux target.
    verify_part(
        &Fetch {
            hash: dev_packed.hash.clone(),
            ..fetch.clone()
        },
        &app,
    )
    .expect("verify_part validates installed target-neutral ios-dev-host on Linux");

    // Seeded refusal: requesting ios-sim-host under Use::IosDeviceStamp fails closed.
    let err = install_parts(
        &fetch,
        &core_manifest,
        Use::IosDeviceStamp,
        &["ios-sim-host"],
        &app,
    )
    .expect_err("mismatched part for Use::IosDeviceStamp must fail closed");
    assert_eq!(err.code, "toolchain.unused-part");
}

#[test]
fn seeded_ios_module_kit_checks_inventory_and_target_without_replacing_the_host() {
    let tmp = tempfile::tempdir().unwrap();
    let object = |platform, signed| {
        let mut object = build_macho64_with_sig(0x0100_000C, Some(platform), signed);
        object[12..16].copy_from_slice(&1u32.to_le_bytes());
        object
    };
    for (part, target, platform, other, suffix) in [
        (Component::IosDevHost, "aarch64-apple-ios", 2, 7, ""),
        (
            Component::IosSimHost,
            "aarch64-apple-ios-sim",
            7,
            2,
            "-simulator",
        ),
    ] {
        let root = tmp.path().join(target);
        let kit = root.join("apple/modules");
        fs::create_dir_all(&kit).unwrap();
        let bundle = root.join("apple/Hello.app");
        fs::create_dir(&bundle).unwrap();
        let host = bundle.join("Hello");
        let executable = build_macho64(0x0100_000C, Some(platform));
        let manifest = root.join("apple/manifest.json");
        let commit = "c".repeat(40);
        fs::write(
            &manifest,
            serde_json::json!({"commit": commit, "target": target}).to_string(),
        )
        .unwrap();
        let good = object(platform, false);
        fs::write(&host, &executable).unwrap();
        let valid = build_bsd_archive(&[("first.o", &good), ("second.o", &good)]);
        let mut files = BTreeMap::new();
        files.insert("ExactHost.o".to_string(), good.clone());
        for library in [
            "Session",
            "Modules",
            "AppModules",
            "Vectors",
            "ClipboardAdapter",
        ] {
            files.insert(format!("libExact{library}.a"), valid.clone());
        }
        let triple = format!("arm64-apple-ios16.0{suffix}");
        let interface = |module: &str, target: &str| {
            format!(
                "// swift-interface-format-version: 1.0\n\
                 // swift-module-flags: -target {target} -module-name {module}\n"
            )
            .into_bytes()
        };
        let binary = |module: &str, target: &str| {
            [
                b"\xe2\x9c\xa8\x0e".as_slice(),
                module.as_bytes(),
                b"\0",
                target.as_bytes(),
                b"\0",
            ]
            .concat()
        };
        for module in ["ExactModules", "ExactAppModules"] {
            files.insert(
                format!("{module}.swiftinterface"),
                interface(module, &triple),
            );
            files.insert(format!("{module}.swiftmodule"), binary(module, &triple));
        }
        let index = kit.join("index.json");
        let mut record = serde_json::json!({"abi":1,"commit":commit,"target":target,"files":{}});
        for (name, bytes) in &files {
            fs::write(kit.join(name), bytes).unwrap();
            record["files"][name] = crate::digest(bytes).into();
        }
        fs::write(&index, record.to_string()).unwrap();
        // Keep the index consistent so each mutation reaches the payload check.
        let replace = |name: &str, bytes: &[u8]| {
            fs::write(kit.join(name), bytes).unwrap();
            let mut changed = record.clone();
            changed["files"][name] = crate::digest(bytes).into();
            fs::write(&index, changed.to_string()).unwrap();
        };
        let verify = || payload::verify_directory(part, &root, target, true);
        let refuse = |seed| {
            let refusal = verify().expect_err(seed);
            assert_eq!(refusal.code, "toolchain.payload-invalid", "{seed}");
        };
        refuse("a complete module kit with no listed template");
        let listed = serde_json::json!({
            "commit": commit, "target": target,
            "hosts": [{"bundle_dir": "apple/Hello.app", "executable_name": "Hello", "executable_sha256": crate::digest(&executable)}]
        });
        fs::write(&manifest, listed.to_string()).unwrap();
        verify().expect("complete SDK kit and host");
        // Device Rust archives can target iOS 10.0 with LC_VERSION_MIN_IPHONEOS.
        let mut legacy = good[..48].to_vec();
        for (offset, value) in [(20, 16u32), (32, 0x25), (36, 16), (40, 10 << 16)] {
            legacy[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let rust = build_bsd_archive(&[("compiler_builtins.o", &legacy)]);
        replace("libExactSession.a", &rust);
        if platform == 2 {
            verify().expect("device Rust objects carrying LC_VERSION_MIN_IPHONEOS");
        } else {
            refuse("device-only deployment command in a simulator archive");
        }
        replace("libExactSession.a", &files["libExactSession.a"]);
        legacy[12..16].copy_from_slice(&2u32.to_le_bytes());
        fs::write(&host, &legacy).unwrap();
        refuse("legacy command in the prebuilt executable");
        fs::write(&host, &executable).unwrap();
        fs::remove_file(&index).unwrap();
        refuse("missing index");
        for (key, wrong) in [
            ("abi", serde_json::json!(2)),
            ("target", serde_json::json!("aarch64-apple-darwin")),
            ("commit", serde_json::json!("a".repeat(40))),
            ("extra", serde_json::json!(true)),
        ] {
            let mut changed = record.clone();
            changed[key] = wrong;
            fs::write(&index, changed.to_string()).unwrap();
            refuse(key);
        }
        fs::write(&index, record.to_string()).unwrap();
        fs::remove_file(&host).unwrap();
        refuse("the kit cannot replace the executable");
        fs::write(&host, &executable).unwrap();
        let outside = root.join("apple/ExactModules.swiftmodule");
        fs::write(&outside, &files["ExactModules.swiftmodule"]).unwrap();
        refuse("Swift module outside the kit");
        fs::write(&outside, &good).unwrap();
        refuse("native object disguised as a Swift module outside the kit");
        fs::remove_file(outside).unwrap();
        fs::write(kit.join("ExactHost.o"), [&good[..], &[0]].concat()).unwrap();
        refuse("stale digest on a well-formed object");
        fs::write(kit.join("ExactHost.o"), &good).unwrap();
        for (name, bad) in [
            ("ExactHost.o", object(other, false)),
            ("ExactHost.o", legacy),
            ("libExactVectors.a", rust),
            ("Clock.o", good.clone()),
            (
                "libExactModules.a",
                build_bsd_archive(&[("first.o", &good), ("wrong.o", &object(other, false))]),
            ),
            (
                "libExactSession.a",
                build_bsd_archive(&[("signed.o", &object(platform, true))]),
            ),
            ("libExactAppModules.a", good.clone()),
            (
                "ExactModules.swiftinterface",
                files["ExactAppModules.swiftinterface"].clone(),
            ),
            ("ExactAppModules.swiftmodule", good.clone()),
            (
                "ExactModules.swiftmodule",
                [&files["ExactAppModules.swiftmodule"][..], b"ExactModules"].concat(),
            ),
            (
                "ExactModules.swiftmodule",
                binary("ExactModules", "arm64-apple-macos14.0"),
            ),
            (
                "ExactModules.swiftinterface",
                interface("ExactModules", "arm64-apple-macos14.0"),
            ),
            (
                "ExactModules.swiftinterface",
                interface(
                    "ExactModules",
                    &format!("{triple} -target x86_64-apple-macos14.0"),
                ),
            ),
            (
                "Other.swiftmodule",
                files["ExactModules.swiftmodule"].clone(),
            ),
            ("Other.json", b"{}".to_vec()),
        ] {
            replace(name, &bad);
            refuse(name);
            if let Some(original) = files.get(name) {
                fs::write(kit.join(name), original).unwrap();
            } else {
                fs::remove_file(kit.join(name)).unwrap();
            }
        }
        let name = "ExactModules.swiftmodule";
        fs::remove_file(kit.join(name)).unwrap();
        record["files"].as_object_mut().unwrap().remove(name);
        fs::write(&index, record.to_string()).unwrap();
        refuse("missing Swift module even when omitted from index");
    }
}

#[test]
fn android_host_still_catches_elf_disguised_as_metadata_and_managed_rust_skips_rlibs() {
    let tmp = tempfile::tempdir().unwrap();
    let android = tmp.path().join("android");
    fs::create_dir_all(&android).unwrap();
    fs::write(
        android.join("libexact.so"),
        build_elf64(3, 183, 16_384, true, &["libc.so"], None, None),
    )
    .unwrap();
    fs::write(android.join("manifest.json"), b"{\"ok\":true}").unwrap();
    payload::verify_directory(
        Component::AndroidHost,
        &android,
        "aarch64-linux-android",
        true,
    )
    .unwrap();
    fs::write(
        android.join("disguised.json"),
        build_elf64(3, 183, 4096, true, &["libc.so"], None, None),
    )
    .unwrap();
    let err = payload::verify_directory(
        Component::AndroidHost,
        &android,
        "aarch64-linux-android",
        true,
    )
    .unwrap_err();
    assert_eq!(err.code, "toolchain.payload-invalid");

    let rust = tmp.path().join("rust");
    let lib = rust.join("rust/lib/rustlib/aarch64-apple-darwin/lib");
    fs::create_dir_all(&lib).unwrap();
    fs::write(lib.join("libcore.rlib"), [0u8; 64]).unwrap();
    payload::verify_directory(Component::ManagedRust, &rust, "aarch64-apple-darwin", false)
        .unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(lib.join("libcore.rlib"), lib.join("link.rlib")).unwrap();
        let err =
            payload::verify_directory(Component::ManagedRust, &rust, "aarch64-apple-darwin", false)
                .unwrap_err();
        assert_eq!(err.code, "toolchain.payload-invalid");
    }
}
