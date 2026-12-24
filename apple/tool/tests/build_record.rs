//! The real resident build returns its decisions with the signed bundle.
use exact_apple_tool::{
    build::{prebuilt, resident::Resident},
    root,
};
use exact_session_host::{BuildInput, BuildRecord, BuildStatus};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime},
};

const TEST: &str = "resident_build_records_the_selected_archive";
const SOURCE: &str = "component App\n  view\n    text \"Build\" testId=\"root\" opacity=0.4\n";

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.exists() {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
}

/// A directory no earlier run can have left behind: a recycled process id gets a new name.
fn fresh_scratch(parent: &str, prefix: &str) -> Scratch {
    let parent = root().join(parent);
    fs::create_dir_all(&parent).unwrap();
    let started = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    for attempt in 0u32.. {
        let name = format!("{prefix}-{}-{started}-{attempt}", std::process::id());
        match fs::create_dir(parent.join(&name)) {
            Ok(()) => return Scratch(parent.join(name)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create {}: {error}", parent.join(name).display()),
        }
    }
    unreachable!("the attempts are unbounded")
}

/// Cargo's intermediates for this run's key, which its checked build marked reusable. The run's
/// wrapper path makes the key, and so the directory, its own.
fn verified_inputs(publication: &exact_session_host::BuildPublication) -> Scratch {
    let inputs = root()
        .join("target/skelios")
        .join(&publication.selection["catalogue"])
        .join(format!("inputs-{}", publication.cache_key));
    assert!(inputs.join("verified").is_file(), "{}", inputs.display());
    Scratch(inputs)
}

fn steps(record: &BuildRecord) -> Vec<(&str, BuildStatus)> {
    record
        .steps
        .iter()
        .map(|step| (step.name.as_str(), step.status))
        .collect()
}

fn edited_plan(record: &BuildRecord, previous: &BuildRecord) -> Result<(), &'static str> {
    if record.previous_key.as_deref() != Some(&previous.key) || record.key == previous.key {
        return Err("the edit kept the previous publication key");
    }
    let plan = record.steps.first().ok_or("missing plan decision")?;
    if plan.inputs.len() != 1 || plan.inputs[0].file != "app.contract" {
        return Err("expected app.contract to name the rebuilt plan's input");
    }
    Ok(())
}

fn catalogue_files(dir: &Path) -> BTreeSet<PathBuf> {
    fn visit(dir: &Path, parent: &Path, files: &mut BTreeSet<PathBuf>) {
        for entry in fs::read_dir(dir.join(parent)).unwrap() {
            let entry = entry.unwrap();
            let path = parent.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                visit(dir, &path, files);
            }
            files.insert(path);
        }
    }
    let mut files = BTreeSet::new();
    visit(dir, Path::new(""), &mut files);
    files
}

fn executable_checksum(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("executable.sha256")).expect("catalogue must keep the executable checksum")
}

fn cargo_archive_status(report: &Path) -> BuildStatus {
    let messages = fs::read_to_string(report).expect("capture the actual Cargo archive invocation");
    let decisions = messages
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|row| {
            row["reason"] == "compiler-artifact"
                && row["target"]["name"] == "exact_apple_development"
        })
        .map(|row| {
            row["fresh"]
                .as_bool()
                .expect("Cargo reports artifact freshness")
        })
        .collect::<Vec<_>>();
    let [fresh] = decisions.as_slice() else {
        panic!("expected one Cargo decision for the selected archive, got {decisions:?}");
    };
    eprintln!("Cargo selected archive fresh={fresh}");
    if *fresh {
        BuildStatus::Reused
    } else {
        BuildStatus::Rebuilt
    }
}

fn assert_field_defines(build: &BuildRecord) {
    let publication = build.publication.as_ref().unwrap();
    let swift = &publication.selection["swift flag selection"];
    let args: Vec<_> = swift.split_whitespace().collect();
    for flag in [
        "RESIDENT",
        "FIELD",
        "FIELD_CHANGE",
        "FIELD_POLICY",
        "FIELD_INPUT",
        "FIELD_KEYS",
        "HOVER",
    ] {
        assert!(
            args.windows(2).any(|pair| pair == ["-D", flag]),
            "{} omitted {flag}: {swift}",
            publication.selection["catalogue"],
        );
    }
}

fn calls_record(dir: &Path) {
    let app = dir.join("calls");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.contract"),
        "type Label = {\n  title: string,\n}\n\ncomponent App:\n  resource first = greet(\"Hello\") as shape Label\n  view:\n    text first.title\n",
    )
    .unwrap();
    let cold = Resident::launch("build-why-calls", &dir.join("calls-cold"), &app).unwrap();
    let record = cold.build();
    let publication = record.publication.as_ref().unwrap();
    assert_eq!(record.steps[2].status, BuildStatus::Rebuilt);
    let _inputs = verified_inputs(publication);
    let cache = Scratch(
        PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache/exact3/ios-development")
            .join(&publication.cache_key),
    );
    assert!(cache.0.is_dir());
    assert_eq!(publication.selection["catalogue"], "rust-app-calls");
    assert!(publication.selection["swift flag selection"]
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair == ["-D", "APP_CALLS"]));
    assert_field_defines(record);
    let warm = Resident::launch("build-why-calls", &dir.join("calls-warm"), &app).unwrap();
    assert_eq!(warm.build().steps[2].status, BuildStatus::Reused);
    assert_eq!(warm.build().publication.as_ref(), Some(publication));
    assert_field_defines(warm.build());
}

fn walk(dir: &Path) {
    use BuildStatus::{Rebuilt, Reused};
    let expected = |archive, link| {
        [
            ("hello.plan", Rebuilt),
            ("libexact_apple_development.a", archive),
            ("resident link", link),
            ("bundle assembly", Rebuilt),
            ("signing", Rebuilt),
        ]
    };
    let app = dir.join("app");
    fs::create_dir(&app).unwrap();
    let source = app.join("app.contract");
    fs::write(&source, SOURCE).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Build","app":{"id":"dev.exact.build","name":"Build"}}"#,
    )
    .unwrap();

    let report = dir.join("cargo-resident.jsonl");
    let key = prebuilt::key().unwrap();
    let cache = Scratch(
        PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache/exact3/ios-development")
            .join(&key),
    );
    assert!(
        !cache.0.exists(),
        "test catalogue key was already published"
    );
    let control = std::env::var_os("EXACT_TEST_MAIN_RESIDENT_CATALOGUE").map(PathBuf::from);
    if let Some(control) = &control {
        let files = catalogue_files(control);
        let checksum = executable_checksum(control);
        assert!(Command::new("/usr/bin/ditto")
            .args([control, &cache.0])
            .status()
            .unwrap()
            .success());
        let restored =
            Resident::launch_with("build-why", &dir.join("legacy"), &app, false, |stage| {
                assert_eq!(
                    stage, "bundle assembly",
                    "legacy catalogue must skip compilation"
                );
                Ok(())
            })
            .expect("warm open must accept the main builder's catalogue");
        assert_eq!(steps(restored.build()), expected(Reused, Reused));
        assert!(!report.exists(), "warm open invoked Cargo rustc");
        assert_eq!(catalogue_files(&cache.0), files);
        assert_eq!(executable_checksum(&cache.0), checksum);
        fs::remove_dir_all(&cache.0).unwrap();
    }

    let out = dir.join("product");
    let product = Resident::launch("build-why", &out, &app).unwrap();
    let initial = product.build();
    let publication = initial.publication.as_ref().unwrap();
    assert_eq!(publication.cache_key, key);
    let _inputs = verified_inputs(publication);
    let files = catalogue_files(&cache.0);
    assert!(files.contains(Path::new("executable.sha256")), "{files:?}");
    assert!(
        !files.contains(Path::new("build-settings.json")),
        "{files:?}"
    );
    if let Some(control) = &control {
        assert_eq!(files, catalogue_files(control));
    }

    assert_eq!(initial.target, "ios/publication");
    assert_eq!(publication.bundle_bytes, product.bundle_bytes);
    assert_eq!(publication.executable_bytes, product.executable_bytes);
    assert_eq!(publication.selection["mode"], "development");
    assert_eq!(publication.selection["catalogue"], "rust-vectors-native");
    assert!(publication.selection["sdk"].starts_with("iPhoneSimulator"));
    assert_field_defines(initial);
    assert_eq!(publication.selection["rust features"], "default");
    let cold_archive = cargo_archive_status(&report);
    fs::remove_file(&report).unwrap();
    if control.is_none() {
        assert_eq!(
            cold_archive, Rebuilt,
            "the cold wrapper must rebuild the archive"
        );
    }
    assert_eq!(steps(initial), expected(cold_archive, Rebuilt));
    assert!(initial.steps.iter().all(|step| step
        .reason
        .as_ref()
        .is_some_and(|reason| !reason.is_empty())));
    assert_eq!(
        fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<std::collections::BTreeSet<_>>(),
        ["Hello.app", "link.map", "product.json", "source"]
            .map(str::to_owned)
            .into(),
        "the resident build must leave only its established product outputs"
    );

    let warm = Resident::launch("build-why", &dir.join("warm"), &app).unwrap();
    let warm = warm.build();
    assert_eq!(warm.key, initial.key);
    assert_eq!(steps(warm), expected(Reused, Reused));
    assert!(!report.exists(), "restoring the catalogue ran Cargo rustc");
    let cached = warm.publication.as_ref().unwrap();
    assert_eq!(cached, publication);
    for step in &warm.steps[1..3] {
        assert!(step.reason.as_ref().unwrap().contains(&cached.cache_key));
    }

    fs::write(&source, SOURCE.replace("opacity=0.4", "opacity=0.6")).unwrap();
    let edited = product
        .replace(
            "build-why",
            &dir.join("edited"),
            &source,
            Some(BuildInput {
                file: "app.contract".into(),
                range: None,
            }),
        )
        .unwrap();
    assert_eq!(steps(edited.build()), expected(Reused, Reused));
    edited_plan(edited.build(), initial).unwrap();

    let failure = Resident::launch_with("build-why", &dir.join("refused"), &app, false, |stage| {
        assert_eq!(stage, "bundle assembly");
        Err("seeded bundle assembly refusal".into())
    });
    assert!(failure
        .err()
        .unwrap()
        .to_string()
        .contains("seeded bundle assembly refusal"));

    // This key belongs to the wrapper created for this test. Keep Cargo's archive.
    fs::remove_dir_all(&cache.0).unwrap();
    let linked = Resident::launch("build-why", &dir.join("fresh-archive"), &app).unwrap();
    let fresh_archive = cargo_archive_status(&report);
    assert_eq!(
        fresh_archive, Reused,
        "Cargo should keep the just-built archive"
    );
    let accepts = |build: &BuildRecord| {
        if steps(build) != expected(fresh_archive, Rebuilt)
            || build.steps[1].reason.as_deref() != Some("Cargo reported the selected archive fresh")
        {
            return Err(
                "cache miss must reuse the Cargo-fresh archive and rebuild the resident link",
            );
        }
        assert!(build.steps[2]
            .reason
            .as_ref()
            .unwrap()
            .contains(&publication.cache_key));
        Ok(())
    };
    accepts(linked.build()).unwrap();
    let mut hard_coded = linked.build().clone();
    hard_coded.steps[1].status = Rebuilt;
    assert_eq!(
        accepts(&hard_coded).unwrap_err(),
        "cache miss must reuse the Cargo-fresh archive and rebuild the resident link"
    );
    eprintln!(
        "archive comparator rejected the changed record: {}",
        accepts(&hard_coded).unwrap_err()
    );
    calls_record(dir);
    competing_resident_stamp_is_refused();
}

#[test]
#[ignore = "builds and signs a cold and warm resident publication with the simulator SDK"]
fn resident_build_records_the_selected_archive() {
    if let Some(dir) = std::env::var_os("EXACT_TEST_BUILD_RECORD") {
        let started = Instant::now();
        walk(Path::new(&dir));
        eprintln!(
            "resident build record walk: {:.3}s",
            started.elapsed().as_secs_f64()
        );
        return;
    }
    // The warm phases run in the child below and share this invocation's directory.
    let scratch = fresh_scratch("target/skelios", "build-why");
    let compiler = scratch.0.join("rustc-workspace");
    // A distinct wrapper gives the fixture its own resident publication key.
    fs::write(
        &compiler,
        "#!/bin/sh\ncase \"$1\" in -*) exec rustc \"$@\";; esac\nexec \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&compiler, fs::Permissions::from_mode(0o755)).unwrap();
    // The control and lane need the same Cargo wrapper to compare linked bytes.
    let compiler = std::env::var_os("EXACT_TEST_MAIN_RESIDENT_WRAPPER")
        .map(PathBuf::from)
        .unwrap_or(compiler);
    let cargo = scratch.0.join("cargo");
    fs::write(
        &cargo,
        r#"#!/bin/sh
if [ "$1" = rustc ] && [ "$4" = exact-apple-development ]; then
    "$EXACT_TEST_REAL_CARGO" "$@" > "$EXACT_TEST_CARGO_REPORT"
    result=$?
    cat "$EXACT_TEST_CARGO_REPORT"
    exit "$result"
fi
exec "$EXACT_TEST_REAL_CARGO" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let previous_path = std::env::var_os("PATH").unwrap();
    let path = std::env::join_paths(
        std::iter::once(scratch.0.clone()).chain(std::env::split_paths(&previous_path)),
    )
    .unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture", TEST])
        .env("PATH", path)
        .env("EXACT_TEST_REAL_CARGO", env!("CARGO"))
        .env(
            "EXACT_TEST_CARGO_REPORT",
            scratch.0.join("cargo-resident.jsonl"),
        )
        .env("EXACT_TEST_BUILD_RECORD", &scratch.0)
        .env("RUSTC_WORKSPACE_WRAPPER", compiler)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{}\n{log}",
        String::from_utf8_lossy(&output.stdout)
    );
    eprint!("{log}");
}

fn competing_resident_stamp_is_refused() {
    let scratch = fresh_scratch("target", "build-collision");
    let app = scratch.0.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Build","app":{"id":"dev.exact.build","name":"Build"}}"#,
    )
    .unwrap();
    let source = app.join("app.contract");
    fs::write(&source, SOURCE).unwrap();
    let out = scratch.0.join("product");
    let first = Resident::launch("build-collision", &out, &app).unwrap();
    let plan = first.bundle.join("hello.plan");
    let before = fs::read(&plan).unwrap();
    fs::write(&source, SOURCE.replace("opacity=0.4", "opacity=0.6")).unwrap();
    let second = exact_apple_tool::build::build_resident_from("build-collision", &out, &source);
    let diagnostic = match second {
        Err(error) => error.to_string(),
        Ok(_) => panic!(
            "second stamp took a directory held for install; first plan overwritten: {}",
            fs::read(&plan).unwrap() != before
        ),
    };
    assert!(
        diagnostic.contains("resident output") && diagnostic.contains("owning session"),
        "{diagnostic}"
    );
    assert_eq!(fs::read(&plan).unwrap(), before);
    drop(first);
    let next =
        exact_apple_tool::build::build_resident_from("build-collision", &out, &source).unwrap();
    assert_ne!(fs::read(next.bundle.join("hello.plan")).unwrap(), before);
    let competing = Resident::launch("build-collision", &out, &app);
    assert!(competing
        .err()
        .unwrap()
        .to_string()
        .contains("owning session"));
    eprintln!("{diagnostic}");
}
