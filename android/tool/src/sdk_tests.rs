use super::*;

const RECIPE_FLAGS: &[&[&str]] = &[
    &["--config", "toolchain/device/release.toml"],
    &["-Zbuild-std=std,panic_abort"],
    &["-Zbuild-std-features=optimize_for_size"],
    &["-Zunstable-options"],
];

fn check_recipe(args: &[String]) -> Result<()> {
    let end = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    let args = &args[..end];
    let missing: Vec<_> = RECIPE_FLAGS
        .iter()
        .filter(|flags| !args.windows(flags.len()).any(|window| window == **flags))
        .map(|flags| flags.join(" "))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "missing Android device recipe flags: {}",
            missing.join(", ")
        ))
    }
}

#[test]
fn seeded_build_std_in_rustc_arguments_is_refused() {
    let mut args = build::hello_link_args();
    let index = args
        .iter()
        .position(|arg| arg.starts_with("-Zbuild-std="))
        .unwrap();
    let misplaced = args.remove(index);
    let refusal = format!("missing Android device recipe flags: {misplaced}");
    args.extend(["--".into(), misplaced]);
    assert_eq!(check_recipe(&args).unwrap_err(), refusal);
    println!("{refusal}");
}

#[test]
fn seeded_recipe_without_each_size_flag_is_refused() {
    let args = build::hello_link_args();
    check_recipe(&args).unwrap();
    for flags in RECIPE_FLAGS {
        let mut seed = args.clone();
        let start = seed
            .windows(flags.len())
            .position(|window| window == *flags)
            .unwrap();
        seed.drain(start..start + flags.len());
        let refusal = check_recipe(&seed).unwrap_err();
        assert_eq!(
            refusal,
            format!("missing Android device recipe flags: {}", flags.join(" "))
        );
        println!("{refusal}");
    }
}

#[test]
fn android_fingerprint_tracks_the_remapping_wrapper() {
    use std::{env, ffi::OsStr, fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

    if env::var_os("EXACT_ANDROID_WRAPPER_TEST").is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "sdk_tests::android_fingerprint_tracks_the_remapping_wrapper",
            ])
            .env("EXACT_ANDROID_WRAPPER_TEST", "1")
            .env("RUSTC_WRAPPER", "/usr/bin/env")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert_eq!(
        env::var_os("RUSTC_WRAPPER").as_deref(),
        Some(OsStr::new("/usr/bin/env"))
    );
    use sha2::{Digest, Sha256};

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    let device = root.join("toolchain/device");
    write_device_recipe(&root);
    fs::create_dir(root.join(".cargo")).unwrap();
    fs::write(
        root.join(".cargo/config.toml"),
        "[env]\nEXACT_REMAP_ROOT = { value = '/not-the-checkout', force = true }\n",
    )
    .unwrap();
    let wrapper = device.join("remap-rustc");
    let first = "#!/bin/sh\nprintf 'first: %s: %s\\n' \"$0\" \"$EXACT_REMAP_ROOT\" >&2\nexit 42\n";
    let second = first.replace("first:", "second:");
    fs::write(&wrapper, first).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'exact-android-hello'\nversion = '0.0.0'\n[lib]\npath = 'lib.rs'\n",
    )
    .unwrap();
    fs::write(root.join("lib.rs"), "").unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"exact-android-hello\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    let command = || {
        build::hello_link_command(
            || {
                let mut cargo = Command::new(env!("CARGO"));
                cargo
                    .current_dir(&root)
                    .env("CARGO_TARGET_DIR", root.join("target"));
                cargo
            },
            &root,
            &root.join("target"),
            Path::new("clang"),
            &root.join("hello.plan"),
        )
        .unwrap()
    };
    let snapshot = |command: &Command| {
        let path = PathBuf::from(
            command
                .get_envs()
                .find(|(name, _)| *name == "RUSTC_WRAPPER")
                .unwrap()
                .1
                .unwrap(),
        );
        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            path.file_name().unwrap(),
            format!("remap-rustc-{:x}", Sha256::digest(bytes)).as_str()
        );
        path
    };
    let probe = |mut command: Command, path: &Path, marker, checkout: &Path| {
        let output = command.output().unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            !output.status.success() && error.contains("exit status: 42"),
            "{error}"
        );
        assert!(
            error.contains(&format!(
                "{marker}: {}: {}",
                path.display(),
                checkout.display()
            )),
            "{error}"
        );
    };

    let mut original = command();
    let first_snapshot = snapshot(&original);
    original.env_remove("RUSTC_WRAPPER");
    fs::write(&wrapper, &second).unwrap();
    probe(original, &first_snapshot, "first", &root);
    let mut seed = command();
    seed.env_remove("RUSTC_WRAPPER");
    seed.args([
        "--config",
        &format!("build.rustc-wrapper={:?}", wrapper.to_str().unwrap()),
    ]);
    probe(seed, &wrapper, "second", Path::new("/not-the-checkout"));
    let second_command = command();
    let second_snapshot = snapshot(&second_command);
    assert_ne!(first_snapshot, second_snapshot);
    probe(second_command, &second_snapshot, "second", &root);

    let flags = |command: &Command| {
        command
            .get_envs()
            .find(|(key, _)| *key == "CARGO_ENCODED_RUSTFLAGS")
            .unwrap()
            .1
            .unwrap()
            .to_owned()
    };
    let changed = flags(&command());
    assert!(changed
        .to_str()
        .unwrap()
        .split('\x1f')
        .filter_map(|arg| arg.strip_prefix("-Clink-arg=-Wl,"))
        .any(|opts| opts.split(',').any(|opt| opt == "--icf=all")));
    fs::write(&wrapper, first).unwrap();
    assert_ne!(flags(&command()), changed);
    assert_eq!(
        fs::metadata(first_snapshot).unwrap().permissions().mode() & 0o777,
        0o555
    );
}

#[test]
fn rust_src_requires_both_inputs_to_open_for_reading() {
    use std::{fs, io};

    let directory = tempfile::tempdir().unwrap();
    let library = directory.path();
    fs::create_dir(library.join("std")).unwrap();
    let files = [library.join("Cargo.lock"), library.join("std/Cargo.toml")];
    for file in &files {
        fs::write(file, "").unwrap();
    }
    sdk::check_rust_src(library, "pinned").unwrap();
    for denied in files {
        let mut denied_opens = 0;
        let error = sdk::check_rust_src_with(library, "pinned", |file| {
            if file == denied {
                denied_opens += 1;
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                fs::File::open(file)
            }
        });
        assert_eq!(denied_opens, 1, "{}", denied.display());
        assert_eq!(
            error.unwrap_err(),
            "rust-src is missing for pinned; run rustup component add rust-src --toolchain pinned"
        );
    }
}

fn write_device_recipe(workspace: &Path) {
    let device = workspace.join("toolchain/device");
    std::fs::create_dir_all(&device).unwrap();
    std::fs::write(
        device.join("release.toml"),
        include_bytes!("../../../toolchain/device/release.toml"),
    )
    .unwrap();
}

#[test]
fn exports_the_link_when_cargo_uses_an_external_target() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    let workspace = root.join("checkout");
    fs::create_dir_all(workspace.join(".cargo")).unwrap();
    let target = workspace.join("target");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o555)).unwrap();
    let manifest = workspace.join("android/hello/Cargo.toml");
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    fs::write(
        workspace.join("Cargo.toml"),
        "[workspace]\nmembers = ['android/hello']\n",
    )
    .unwrap();
    fs::write(
        &manifest,
        "[package]\nname = 'exact-android-hello'\nversion = '0.0.0'\n[lib]\npath = 'lib.rs'\n",
    )
    .unwrap();
    fs::write(manifest.with_file_name("lib.rs"), "").unwrap();
    let external = root.join("external-target");
    fs::write(
        workspace.join(".cargo/config.toml"),
        format!("[build]\ntarget-dir = {:?}\n", external.to_str().unwrap()),
    )
    .unwrap();
    write_device_recipe(&workspace);
    let wrapper = include_bytes!("../../../toolchain/device/remap-rustc");
    fs::write(workspace.join("toolchain/device/remap-rustc"), wrapper).unwrap();
    let plan = root.join("stage/hello.plan");
    fs::create_dir(plan.parent().unwrap()).unwrap();
    let message = serde_json::json!({
        "reason": "compiler-artifact",
        "target": {"name": "hello_android"},
        "manifest_path": manifest,
        "filenames": [external.join("libhello_android.so")],
    });
    let plan_bytes = contract::compile("component App:\n  view:\n    text \"Hello\"\n")
        .unwrap()
        .encode();
    fs::write(&plan, &plan_bytes).unwrap();
    let stage = || {
        build::staged_hello_command(
            || {
                let mut cargo = Command::new(env!("CARGO"));
                cargo
                    .current_dir(&workspace)
                    .env_remove("CARGO_TARGET_DIR")
                    .env_remove("CARGO_BUILD_TARGET_DIR");
                cargo
            },
            &workspace,
            Path::new("clang"),
            &plan,
        )
        .unwrap()
    };
    let command = stage();
    let code = |command: &Command| {
        command
            .get_envs()
            .find(|(name, _)| *name == "EXACT_ORIGIN_CODE")
            .unwrap()
            .1
            .unwrap()
            .to_owned()
    };
    assert_eq!(code(&command), "paged");
    let row = contract::compile("type Row = { pin: bool = false }\ncomponent App:\n  state row = Row()\n  view:\n    text (row.pin ? \"yes\" : \"no\")\n").unwrap();
    fs::write(&plan, row.encode()).unwrap();
    assert_eq!(code(&stage()), "paged+defaults");
    let shared = contract::compile(
        r#"fn score(x: number) -> number = x * 31 + x * 17 - x % 7
component App:
  state n = 1
  view:
    text `${score(n)} ${score(n+1)} ${score(n+2)}`
"#,
    )
    .unwrap();
    fs::write(&plan, shared.encode()).unwrap();
    assert_eq!(code(&stage()), "paged+functions");
    use sha2::{Digest, Sha256};
    let snapshot = Path::new(
        command
            .get_envs()
            .find(|(name, _)| *name == "RUSTC_WRAPPER")
            .unwrap()
            .1
            .unwrap(),
    );
    let bound_wrapper = fs::read(snapshot).unwrap();
    assert_eq!(
        snapshot.parent(),
        Some(external.join("android-link-inputs").as_path())
    );
    assert!(bound_wrapper.ends_with(wrapper.strip_prefix(b"#!/bin/sh\n").unwrap()));
    for (name, bytes, mode) in [
        ("hello-plan", plan_bytes.as_slice(), 0o444),
        ("remap-rustc", bound_wrapper.as_slice(), 0o555),
    ] {
        let path = external
            .join("android-link-inputs")
            .join(format!("{name}-{:x}", Sha256::digest(bytes)));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            mode
        );
    }

    let mut cargo = Command::new("/bin/sh");
    cargo
        .arg("-ec")
        .arg(
            r#"
            [ "$2" = --artifact-dir ]
            [ "${3%/*}" = "$0" ]
            printf 'exported library' > "$3/libhello_android.so"
            printf '%s\n' "$1"
        "#,
        )
        .arg(plan.parent().unwrap())
        .arg(message.to_string());
    let manifest = Path::new("android/hello/Cargo.toml");
    let (linked, _) = build::export_hello(&workspace, manifest, &plan, cargo).unwrap();
    assert_eq!(linked.parent(), plan.parent());
    assert_eq!(fs::read(linked).unwrap(), b"exported library");
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}

#[test]
fn plan_setting_is_read_as_data_beside_cargo_warnings() {
    use std::{fs, process::Command};

    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    let checkout = scratch.path().join("checkout");
    fs::create_dir(&home).unwrap();
    fs::create_dir_all(checkout.join(".cargo")).unwrap();
    let cargo = || {
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .current_dir(&checkout)
            .env("CARGO_HOME", &home)
            .env("RUSTC_BOOTSTRAP", "1");
        cargo
    };
    // Cargo warns on stderr that an extensionless config file is deprecated.
    let config = checkout.join(".cargo/config");
    for (setting, forced) in [
        ("", Some(false)),
        ("[env]\n", Some(false)),
        ("[env]\nEXACT_ANDROID_PLAN = '/scalar.plan'\n", Some(false)),
        (
            "[env]\nEXACT_ANDROID_PLAN = { value = '/table.plan' }\n",
            Some(false),
        ),
        (
            "[env]\nEXACT_ANDROID_PLAN = { value = '/forced.plan', force = true }\n",
            Some(true),
        ),
        ("[env]\nEXACT_ANDROID_PLAN = 7\n", None),
        ("[env]\nEXACT_ANDROID_PLAN = [\n", None),
        (PROBE_TABLE, Some(false)),
        (
            "[env]\nEXACT_ANDROID_PLAN_PROBE = { value = 'local' }\nEXACT_ANDROID_PLAN = { value = '/forced.plan', force = true }\n",
            Some(true),
        ),
        ("env = 7\n", None),
    ] {
        fs::write(&config, format!("{setting}[build]\njobs = 1\n")).unwrap();
        let warning = cargo()
            .args(["config", "get", "build.jobs"])
            .args(["--format=json-value", "-Zunstable-options"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&warning.stderr);
        assert!(
            stderr.starts_with("warning: ") && stderr.contains("deprecated"),
            "{stderr}"
        );
        assert_eq!(build::cargo_forces_plan(cargo()).ok(), forced, "{setting}");
        if setting.is_empty() {
            // The exact-stderr reader this replaces refuses the same unforced checkout.
            let old = cargo()
                .args(["config", "get", "env.EXACT_ANDROID_PLAN"])
                .args(["--format=json-value", "-Zunstable-options"])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&old.stderr);
            assert!(
                !old.status.success()
                    && stderr.contains("config value `env.EXACT_ANDROID_PLAN` is not set")
                    && stderr.trim() != "error: config value `env.EXACT_ANDROID_PLAN` is not set",
                "{stderr}"
            );
        }
        if setting == PROBE_TABLE {
            // A probe key injected beside the checkout's own table cannot merge with it.
            let probe = cargo()
                .args(["config", "get", "env", "--format=json-value", "-Zunstable-options"])
                .args(["--config", "env.EXACT_ANDROID_PLAN_PROBE=\"\""])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&probe.stderr);
            assert!(
                !probe.status.success() && stderr.contains("failed to merge"),
                "{stderr}"
            );
        }
    }
}

const PROBE_TABLE: &str = "[env]\nEXACT_ANDROID_PLAN_PROBE = { value = 'local' }\n";
