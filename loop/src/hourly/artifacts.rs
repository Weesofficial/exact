//! Derive artifacts from Cargo's JSON; unrecognized commands remain declared shell commands.
use super::deadlines::{PhaseError, HELPER_LIMIT};
use crate::process::{capture, command_output, program, run_until, Output};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

mod evidence;
#[cfg(test)]
mod evidence_tests;
#[cfg(test)]
mod workspace_tests;
mod workspaces;
pub(crate) use evidence::{
    chained_bun_steps, libtest_count, needs_test_evidence, refuse_empty_tests, steps, Step, Targets,
};
pub(crate) use workspaces::{
    directory as workspace_directory, identify, relative_manifest, Workspaces,
};

type Env = BTreeMap<String, String>;

#[doc(hidden)]
pub fn planned_private_targets(
    root: &Path,
    platform: crate::units::Platform,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let units = crate::units::Units::load(root, None)?;
    let mut targets = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    // A prune keeps every tier's targets, so the plan is their union.
    for tier in super::Tier::EVERY {
        let commands = super::commands_in(&units, platform, tier);
        let layout = super::Dispatch::with_timings(root, &units, &commands, Default::default());
        let pool = layout.early_targets();
        for ((name, job), row) in layout.targets.into_iter().zip(&layout.jobs).zip(commands) {
            let pooled = job.exclusive.iter().any(|r| r == super::schedule::EARLY_TARGET);
            for name in name.into_iter().chain(pool.iter().filter(|_| pooled).cloned()) {
                targets.entry(name).or_default().extend(row.units.iter().cloned());
            }
        }
    }
    Ok(targets.into_iter().map(|(name, ids)| (name, ids.into_iter().collect())).collect())
}

fn capture_before(root: &Path, args: &[&str], deadline: Instant) -> Result<String, PhaseError> {
    let mut command = Command::new(args[0]);
    command.args(&args[1..]).current_dir(root);
    let output = PhaseError::output(run_until(command, || Instant::now() >= deadline, false)?)?;
    if output.success {
        Ok(output.log)
    } else {
        Err(format!("{}: {}", args.join(" "), output.log.trim()).into())
    }
}

#[derive(Clone, Default)]
pub(crate) struct Plan {
    /// Each executable, its directory, its environment and the run header Cargo prints for it.
    pub runs: Vec<(PathBuf, PathBuf, Env, String)>,
    args: Vec<String>,
    snapshots: Vec<std::sync::Arc<tempfile::TempPath>>,
    documentation: Option<Output>,
    pub build_cpu: u64,
    binaries: Env,
}
struct Cargo {
    words: Vec<String>,
    env: Env,
    args: Vec<String>,
    build_only: bool,
    run: bool,
    manifest: Option<String>,
}
impl Cargo {
    fn workspace_test(&self) -> bool {
        self.words[1] == "test"
            && !self.words[2..].iter().any(|word| {
                matches!(
                    word.split('=').next().unwrap(),
                    "--doc" | "--features" | "--no-default-features" | "--all-features"
                ) || word.starts_with("-F")
            })
    }
}

const CARGO_VALUE_FLAGS: &[&str] = &[
    "-p",
    "--manifest-path",
    "--target-dir",
    "--message-format",
    "--artifact-dir",
    "--out-dir",
    "--package",
    "--exclude",
    "--test",
    "--bench",
    "--bin",
    "--example",
    "--features",
    "-F",
    "--target",
    "--profile",
    "--config",
    "-j",
    "--jobs",
    "--color",
];

fn parse(text: &str) -> Option<Cargo> {
    if text.contains(['$', '\n', '\r', ';', '|', '&', '<', '>', '`']) {
        return None;
    }
    let mut words = shlex::split(text)?;
    if words.first().is_some_and(|w| w == "env") {
        words.remove(0);
    }
    let mut env = Env::new();
    while words.first()?.contains('=') {
        let (k, v) =
            words.remove(0).split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))?;
        if !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        env.insert(k, v);
    }
    if words.first()?.as_str() != "cargo"
        || !matches!(words.get(1)?.as_str(), "test" | "build" | "clippy" | "run")
    {
        return None;
    }
    let at = words.iter().position(|w| w == "--").unwrap_or(words.len());
    let args = words.get(at + 1..).unwrap_or_default().to_vec();
    words.truncate(at);
    if words.iter().any(|w| {
        matches!(w.as_str(), "--config" | "--target-dir" | "--help" | "-h" | "--list")
            || w.starts_with("--config=")
            || w.starts_with("--target-dir=")
    }) || ["CARGO_TARGET_DIR", "CARGO", "PATH", "EXACT_HOURLY_PRIVATE_TARGET"]
        .iter()
        .any(|key| env.contains_key(*key))
    {
        return None;
    }
    let build_only = !matches!(words[1].as_str(), "test" | "run")
        || words.iter().any(|w| matches!(w.as_str(), "--no-run" | "--doc"));
    // Positional filters belong to libtest, not the compilation request.
    let (mut i, mut args, mut filters, mut manifest) = (2, args, 0, None);
    while i < words.len() {
        let mv = if words[i] == "--manifest-path" {
            Some((words.get(i + 1)?.clone(), 2))
        } else {
            words[i].strip_prefix("--manifest-path=").map(|v| (v.to_owned(), 1))
        };
        if let Some((path, count)) = mv {
            if manifest.is_some() || path.is_empty() || path.starts_with('-') {
                return None;
            }
            words.splice(i..i + count, [format!("--manifest-path={path}")]);
            manifest = Some(path);
            i += 1;
        } else if CARGO_VALUE_FLAGS.contains(&words[i].as_str()) {
            i += 2;
        } else if words[i].starts_with('-') {
            i += 1;
        } else if words[1] == "test" && filters == 0 {
            filters += 1;
            args.insert(0, words.remove(i));
        } else {
            return None;
        }
    }
    let run = words[1] == "run";
    if manifest.as_ref().is_some_and(|path| {
        path.contains(['*', '?', '[', ']', '~', '{', '}'])
            || text.contains(['(', ')', '#'])
            || args.iter().any(|arg| matches!(arg.as_str(), "--help" | "-h" | "--list"))
    }) {
        return None;
    }
    Some(Cargo { words, env, args, build_only, run, manifest })
}

fn plan_command(text: &str, workspace: Option<&Path>) -> Option<Cargo> {
    parse(text).filter(|c| {
        c.manifest.is_some() == workspace.is_some() && (workspace.is_none() || c.workspace_test())
    })
}

/// Opaque rows retain their shell command and require shared ownership.
pub(crate) fn undeclared(unit: &crate::units::Unit) -> bool {
    if unit.warm {
        return false;
    }
    let check = plan_command(&unit.check, unit.workspaces.check.as_deref());
    let opaque = unit.workspaces.mismatched || check.is_none();
    match &unit.builds {
        Some(reason) => reason.trim().is_empty() || unit.exclusive.is_empty() && opaque,
        None => {
            opaque
                || unit.prepare.is_some() && unit.workspaces.shell_prepare.is_none()
                || unit.workspaces.check.is_none() && check.is_some_and(|c| c.words[1] == "build")
        }
    }
}

/// Only parsed Cargo commands accept the runner's target without an override.
/// Opaque shells and their scripts retain shared ownership, including nested Cargo.
pub(crate) fn shared_writer(unit: &crate::units::Unit) -> bool {
    unit.builds.is_some()
        && !unit.exclusive.is_empty()
        && (unit.workspaces.mismatched
            || plan_command(&unit.check, unit.workspaces.check.as_deref()).is_none()
            || unit.prepare.is_some()
            || unit.build_prepare.as_ref().is_some_and(|p| plan_command(p, None).is_none()))
}

pub(crate) fn check_key(unit: &crate::units::Unit) -> Option<String> {
    if unit.workspaces.mismatched {
        return None;
    }
    Plan::key(&unit.check, unit.workspaces.check.as_deref())
}

pub(super) fn guard_declared(unit: &crate::units::Unit) -> bool {
    if unit.builds.is_some() {
        return !undeclared(unit);
    }
    unit.workspaces.shell_prepare.is_some()
        || !unit.workspaces.mismatched
            && !unit.exclusive.iter().any(|resource| resource == "build-directory")
            && unit
                .prepare
                .as_deref()
                .and_then(parse)
                .is_some_and(|cargo| cargo.words[1] == "build" && cargo.manifest.is_none())
}

/// Cargo package options share their spelling between receipt and doctest selection.
pub(crate) fn option_values<'a>(words: &[&'a str], flag: &str, short: &str) -> Vec<&'a str> {
    let inline = !short.starts_with("--");
    words
        .iter()
        .enumerate()
        .filter_map(|(i, &w)| {
            if w == flag || w == short {
                words.get(i + 1).copied()
            } else if let Some(v) = w.strip_prefix(flag).and_then(|r| r.strip_prefix('=')) {
                Some(v)
            } else {
                inline
                    .then(|| w.strip_prefix(short))
                    .flatten()
                    .map(|v| v.strip_prefix('=').unwrap_or(v))
                    .filter(|v| !v.is_empty())
            }
        })
        .collect()
}

fn glob_matches(mut pattern: &str, mut text: &str) -> bool {
    let mut star = None;
    while let Some(ch) = text.chars().next() {
        if let Some(rest) = pattern.strip_prefix('*') {
            pattern = rest;
            star = Some((pattern, text));
        } else if let Some(rest) = pattern.strip_prefix('?').or_else(|| pattern.strip_prefix(ch)) {
            pattern = rest;
            text = &text[ch.len_utf8()..];
        } else if let Some((suffix, matched)) = star {
            pattern = suffix;
            text = &matched[matched.chars().next().unwrap().len_utf8()..];
            star = Some((pattern, text));
        } else {
            return false;
        }
    }
    pattern.trim_matches('*').is_empty()
}

fn has_target_selector(words: &[String]) -> bool {
    words.iter().any(|w| {
        matches!(
            w.split('=').next().unwrap(),
            "--lib"
                | "--test"
                | "--tests"
                | "--bin"
                | "--bins"
                | "--example"
                | "--examples"
                | "--bench"
                | "--benches"
                | "--all-targets"
        )
    })
}

impl Plan {
    fn cargo(root: &Path, target: Option<&Path>, env: &Env) -> Command {
        let mut command = if let Some(target) = target {
            let mut command = Command::new("sh");
            let script = format!(
                "guard_root=$(pwd -P) || exit 125\n{PRIVATE_CARGO}\nenforce_private \"$@\"\nexec cargo \"$@\""
            );
            command
                .args(["-c", &script, "cargo"])
                .env("CARGO_TARGET_DIR", target)
                .env("EXACT_HOURLY_PRIVATE_TARGET", target);
            command
        } else {
            Command::new("cargo")
        };
        // Cargo gives encoded flags precedence over a unit's explicit RUSTFLAGS.
        if env.contains_key("RUSTFLAGS") {
            command.env_remove("CARGO_ENCODED_RUSTFLAGS");
        }
        command.current_dir(root).envs(env);
        command
    }

    pub fn key(text: &str, workspace: Option<&Path>) -> Option<String> {
        let cargo = plan_command(text, workspace)?;
        let docs = cargo.words[1] == "test" && !has_target_selector(&cargo.words);
        let args = if docs || cargo.words[1] == "clippy" { cargo.args } else { vec![] };
        serde_json::to_string(&(workspace, cargo.words, cargo.env, args)).ok()
    }
    pub fn cacheable(&self) -> bool {
        self.documentation.is_none()
    }
    pub fn for_command(&self, text: &str) -> Self {
        let mut plan = self.clone();
        plan.args = parse(text).unwrap().args;
        plan.build_cpu = 0;
        plan
    }
    pub(super) fn build(
        root: &Path,
        text: &str,
        directory: &Path,
        deadline: Instant,
        (target, workspace): (Option<&Path>, Option<&Path>),
    ) -> Result<Self, PhaseError> {
        let cargo =
            parse(text).ok_or("artifact-command: declare builds with a reason for this command")?;
        if cargo.manifest.is_some() != workspace.is_some()
            || workspace.is_some() && (target.is_none() || !cargo.workspace_test())
        {
            return Err("artifact-workspace: use a tracked manifest in another workspace".into());
        }
        let mut command = Self::cargo(root, target, &cargo.env);
        command.arg(if cargo.run { "build" } else { &cargo.words[1] }).args(&cargo.words[2..]);
        if cargo.words[1] == "test" && !cargo.build_only {
            command.arg("--no-run");
        }
        // Cargo enforces denied warnings in Clippy's rendered diagnostics.
        command.arg(if cargo.words[1] == "clippy" {
            "--message-format=json-render-diagnostics"
        } else {
            "--message-format=json"
        });
        if (cargo.words[1] == "clippy" || cargo.words.iter().any(|w| w == "--doc"))
            && !cargo.args.is_empty()
        {
            command.arg("--").args(&cargo.args);
        }
        let output = PhaseError::output(program(command, deadline)?)?;
        if !output.success && !cargo.words.iter().any(|w| w == "--doc") {
            return Err(PhaseError::failed_output(output.log, "artifact-build: "));
        }
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let mut result =
            Self { args: cargo.args.clone(), build_cpu: output.cpu_ms, ..Self::default() };
        if cargo.words.iter().any(|w| w == "--doc") {
            result.documentation = Some(output);
            return Ok(result);
        }
        let mut metadata_args = vec!["cargo", "metadata", "--format-version", "1", "--no-deps"];
        if let Some(manifest) = cargo.manifest.as_deref() {
            metadata_args.extend(["--manifest-path", manifest]);
        }
        let metadata: serde_json::Value =
            serde_json::from_str(&capture_before(root, &metadata_args, deadline)?)
                .map_err(|e| e.to_string())?;
        let words: Vec<_> = cargo.words.iter().map(String::as_str).collect();
        let named = option_values(&words, "--package", "-p");
        let excluded = option_values(&words, "--exclude", "--exclude");
        let defaults = if cargo.words.iter().any(|w| w == "--workspace" || w == "--all") {
            "workspace_members"
        } else {
            "workspace_default_members"
        };
        let packages: Vec<_> = metadata["packages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| {
                let name = p["name"].as_str().unwrap_or("");
                !excluded.contains(&name)
                    && if named.is_empty() {
                        metadata[defaults].as_array().is_some_and(|ids| ids.contains(&p["id"]))
                    } else {
                        named.iter().any(|s| {
                            glob_matches(s.split('@').next().unwrap(), name) || p["id"] == *s
                        })
                    }
            })
            .collect();
        if packages.is_empty() {
            return Err(format!("artifact-package-selection: no package resolves from {named:?} excluding {excluded:?}; use an existing workspace package name with -p").into());
        }
        let has_doctests =
            packages.iter().flat_map(|p| p["targets"].as_array().unwrap()).any(|t| {
                t["doctest"] == true
                    && t["kind"].as_array().is_some_and(|k| {
                        k.iter().any(|v| matches!(v.as_str(), Some("lib" | "rlib" | "proc-macro")))
                    })
            });
        if !cargo.run && !cargo.build_only && !has_target_selector(&cargo.words) && has_doctests {
            let mut docs = Self::cargo(root, target, &cargo.env);
            docs.args(&cargo.words[1..]).arg("--doc");
            if !cargo.args.is_empty() {
                docs.arg("--").args(&cargo.args);
            }
            let docs = PhaseError::output(program(docs, deadline)?)?;
            result.build_cpu += docs.cpu_ms;
            result.documentation = Some(docs);
        }
        let toolchain = if let Some(t) = cargo
            .env
            .get("RUSTUP_TOOLCHAIN")
            .cloned()
            .or_else(|| std::env::var("RUSTUP_TOOLCHAIN").ok())
        {
            t
        } else {
            capture_before(root, &["rustup", "show", "active-toolchain"], deadline)?
                .split_whitespace()
                .next()
                .ok_or(
                    "artifact-toolchain: select the pinned Rust toolchain with rustup and retry",
                )?
                .to_string()
        };
        let pkg_by_id: HashMap<&str, &serde_json::Value> = metadata["packages"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["id"].as_str().map(|id| (id, p)))
            .collect();
        let lib_env_base: [(&str, Vec<PathBuf>); 2] =
            ["LD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH"].map(|k| {
                (k, std::env::split_paths(&std::env::var_os(k).unwrap_or_default()).collect())
            });
        let mut binaries = Env::new();
        for line in output
            .log
            .lines()
            .filter(|l| l.trim_start().starts_with('{') && l.contains("\"compiler-artifact\""))
        {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            if value["reason"] != "compiler-artifact" {
                continue;
            }
            let Some(exe) = value["executable"].as_str() else { continue };
            let target_kinds = value["target"]["kind"].as_array();
            let is_bin = target_kinds.is_some_and(|k| k.iter().any(|v| v == "bin"));
            let is_test = value["profile"]["test"].as_bool().unwrap_or(false);
            if is_bin && !is_test {
                binaries.insert(
                    format!("CARGO_BIN_EXE_{}", value["target"]["name"].as_str().unwrap()),
                    exe.into(),
                );
            }
            let selected = if cargo.run { is_bin } else { is_test };
            if !selected || cargo.build_only {
                continue;
            }
            let manifest = PathBuf::from(
                value["manifest_path"].as_str().ok_or("artifact has no manifest_path")?,
            );
            let cwd = manifest.parent().unwrap().to_path_buf();
            let package = value["package_id"]
                .as_str()
                .and_then(|id| pkg_by_id.get(id).copied())
                .ok_or("artifact package is absent from metadata")?;
            let mut env = cargo.env.clone();
            let version = package["version"].as_str().unwrap();
            let authors = package["authors"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join(":");
            let pkg_str = |k: &str| package[k].as_str().unwrap_or("").into();
            env.extend([
                ("RUSTUP_TOOLCHAIN".into(), toolchain.clone()),
                ("CARGO_PKG_NAME".into(), pkg_str("name")),
                ("CARGO_PKG_VERSION".into(), pkg_str("version")),
                ("CARGO_PKG_DESCRIPTION".into(), pkg_str("description")),
                ("CARGO_PKG_HOMEPAGE".into(), pkg_str("homepage")),
                ("CARGO_PKG_REPOSITORY".into(), pkg_str("repository")),
                ("CARGO_PKG_LICENSE".into(), pkg_str("license")),
                ("CARGO_PKG_LICENSE_FILE".into(), pkg_str("license_file")),
                ("CARGO_PKG_RUST_VERSION".into(), pkg_str("rust_version")),
                ("CARGO_PKG_README".into(), pkg_str("readme")),
                ("CARGO_PKG_AUTHORS".into(), authors),
                (
                    "CARGO_PKG_VERSION_PRE".into(),
                    version.split_once('-').map_or("", |(_, p)| p).into(),
                ),
                ("CARGO_MANIFEST_DIR".into(), cwd.to_string_lossy().into()),
                ("CARGO_MANIFEST_PATH".into(), manifest.to_string_lossy().into()),
                (
                    "CARGO_CRATE_NAME".into(),
                    value["target"]["name"].as_str().unwrap().replace('-', "_"),
                ),
            ]);
            env.extend(
                ["CARGO_PKG_VERSION_MAJOR", "CARGO_PKG_VERSION_MINOR", "CARGO_PKG_VERSION_PATCH"]
                    .into_iter()
                    .zip(version.split(['.', '-']))
                    .map(|(k, v)| (k.into(), v.into())),
            );
            let exe_parent = Path::new(exe).parent().unwrap();
            for (key, base) in &lib_env_base {
                let paths = std::iter::once(exe_parent).chain(base.iter().map(PathBuf::as_path));
                let joined = std::env::join_paths(paths).map_err(|e| e.to_string())?;
                env.insert((*key).into(), joined.to_string_lossy().into());
            }
            let snapshot = snapshot(Path::new(exe), exe_parent, deadline)?;
            let path = snapshot.to_path_buf();
            result.snapshots.push(std::sync::Arc::new(snapshot));
            let header = if cargo.run {
                String::new()
            } else {
                let src = Path::new(
                    value["target"]["src_path"].as_str().ok_or("artifact has no src_path")?,
                );
                let unit = if target_kinds
                    .is_some_and(|k| k.iter().any(|v| v == "test" || v == "bench"))
                {
                    ""
                } else {
                    "unittests "
                };
                format!(
                    "     Running {unit}{} ({exe})\n",
                    src.strip_prefix(&cwd).unwrap_or(src).display()
                )
            };
            result.runs.push((path, if cargo.run { root.into() } else { cwd }, env, header));
        }
        if !binaries.is_empty() {
            for (_, _, env, _) in &mut result.runs {
                env.extend(binaries.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
        }
        result.binaries = binaries;
        if result.runs.is_empty() && cargo.run && !cargo.build_only {
            return Err("artifact-build: Cargo emitted no test executables; declare builds for this command".into());
        }
        Ok(result)
    }
    pub(super) fn execute(
        &self,
        guard: &Guard,
        deadline: Instant,
        threads: usize,
    ) -> Result<Output, String> {
        let mut total = Output { success: true, code: Some(0), ..Output::default() };
        for (path, cwd, env, header) in &self.runs {
            let mut command = Command::new(path);
            command.current_dir(cwd).envs(env).args(&self.args);
            guard.environment(&mut command);
            command.env(
                "RUST_TEST_THREADS",
                env.get("RUST_TEST_THREADS").cloned().unwrap_or_else(|| threads.to_string()),
            );
            #[cfg(test)]
            let program = |command, deadline| publisher_fixture_program(guard, command, deadline);
            let output = command_output(program(command, deadline))?;
            total.elapsed_ms += output.elapsed_ms;
            total.cpu_ms += output.cpu_ms;
            total.success &= output.success;
            if !output.success {
                total.code = output.code;
            }
            total.timed_out |= output.timed_out;
            total.log.push_str(header);
            total.log.push_str(&output.log);
            if total.timed_out {
                return Ok(total);
            }
        }
        if let Some(docs) = &self.documentation {
            total.success &= docs.success;
            if docs.success {
                // A passing doctest run is completion evidence; Cargo's JSON messages are not.
                for line in docs.log.lines().filter(|line| !line.starts_with('{')) {
                    total.log.push_str(line);
                    total.log.push('\n');
                }
            } else {
                total.code = docs.code;
                total.log.push_str(&docs.log);
            }
        }
        Ok(total)
    }
}

#[cfg(test)]
fn publisher_fixture_program(
    guard: &Guard,
    command: Command,
    deadline: Instant,
) -> Result<Output, String> {
    use super::regressions_tests::{sleeper_pid, PUBLISHER_STARTUP_LIMIT, PUBLISHER_TIMEOUT};

    if std::env::var("EXACT_LOOP_DEADLINE_FIXTURE").as_deref() != Ok("publisher") {
        return program(command, deadline);
    }
    let pid_file = guard.root.join("target/sleeper.pid");
    let startup = Instant::now() + PUBLISHER_STARTUP_LIMIT;
    let mut armed = None;
    let output = run_until(
        command,
        || {
            let now = Instant::now();
            if now < startup && armed.is_none() && sleeper_pid(&pid_file).is_some() {
                armed = Some(now + PUBLISHER_TIMEOUT);
            }
            now >= armed.unwrap_or(startup)
        },
        true,
    )?;
    if armed.is_none() {
        return Err(format!(
            "publisher did not publish the sleeper PID within {PUBLISHER_STARTUP_LIMIT:?}: {}",
            output.log
        ));
    }
    Ok(output)
}

const PRIVATE_CARGO: &str = r##"
resolve_output() (
 case "$1" in /*) path=$1;; ?*) path=./$1;; *) exit 1;; esac
 tail=
 while [ ! -d "$path" ]; do
  [ ! -e "$path" ] && [ ! -L "$path" ] || exit 1
  component=${path##*/}
  case "$component" in
   ..) exit 1;;
   ''|.) ;;
   *) tail="$component/$tail";;
  esac
  path=${path%/*}
  path=${path:-/}
 done
 cd -P "$path" && printf '%s/%s' "${PWD%/}" "$tail"
)

# A per-app archive and its generated links live under this guard's product directory.
owns_session_product() {
 [ "${EXACT_HOURLY_APPLE_SESSION-}" = 1 ] || return 1
 base=$(resolve_output "${guard_directory-}") || return 1
 case "$1" in "${base}products/"?*) return 0;; *) return 1;; esac
}

owns_output() {
 resolved=$(resolve_output "$1") || return 1
 # An override inside an owned directory keeps this row's writes isolated.
 case "$resolved" in "$private_root"*) return 0;; esac
 [ "$resolved" = "${carrier_output-}" ] && return 0
 case "$resolved" in */rust-core/*) owns_session_product "$resolved" && return 0;; esac
 [ "${EXACT_HOURLY_NATIVE_CACHE-}" = 1 ] || return 1
 case "$resolved" in
  "$guard_root/target/skelios/"?*|"$guard_root/target/carrier/host/"*|\
  "$guard_root/.exact/carrier/target/"|"$guard_root/"*/.exact/carrier/target/)
   return 0;;
  *) return 1;;
 esac
}

literal_config_path() {
 directory=${1#*=}
 case "$directory" in
  \"*\") directory=${directory#\"}; directory=${directory%\"}
         case "$directory" in *\\*|*\"*) return 1;; esac;;
  \'*\') directory=${directory#\'}; directory=${directory%\'}
         case "$directory" in *\'*) return 1;; esac;;
  *) return 1;;
 esac
 printf '%s' "$directory"
}

literal_build_output() {
 case "$1" in ''|*'{'*|*'}'*) return 1;; esac
}

owns_build_output() {
 literal_build_output "$1" && owns_output "$1"
}

profile_assignment() {
 case "$1" in profile.*=*) ;; *) return 1;; esac
 key=${1%%=*}
 profile_key=${key#profile.}
 profile_name=${profile_key%%.*}
 [ "$profile_name" != "$profile_key" ] || return 1
 case "$profile_name" in ''|*[!a-zA-Z0-9_-]*) return 1;; esac
 case "${profile_key#*.}" in ''|.*) return 1;; esac
}

checkout_release_config() {
 [ -f "$1" ] && [ ! -L "$1" ] || return 1
 case "$1" in */*) parent=${1%/*};; *) parent=.;; esac
 directory=$(resolve_output "$parent") || return 1
 file="$directory${1##*/}"
 case "$file" in
  "$guard_root/toolchain/device/release.toml") return 0;;
 esac
 # A checkout with an explicitly owned target can use an identical copy.
 checkout=$(pwd -P) || return 1
 [ "${2:-$checkout/target/}" = "$checkout/target/" ] || return 1
 case "$file" in
  "$checkout/toolchain/device/release.toml")
   cmp -s "$1" "$guard_root/toolchain/device/release.toml";;
  *) return 1;;
 esac
}

config_names_path() {
 # Cargo reads an existing path before trying to parse an assignment.
 [ -e "$1" ] || [ -L "$1" ]
}

can_set_rustflags() {
 [ "${EXACT_HOURLY_NATIVE_CACHE-}" = 1 ] || [ "${EXACT_HOURLY_APPLE_SESSION-}" = 1 ]
}

can_read_device_recipe() {
 can_set_rustflags || [ "${EXACT_HOURLY_DEVICE_RECIPE-}" = 1 ]
}

wrapper_snapshot_directory() {
 path=$(literal_config_path "$1") || return 1
 case "$path" in /*/remap-rustc-*) ;; *) return 1;; esac
 digest=${path##*/remap-rustc-}
 case "$digest" in ''|*[!0-9a-f]*) return 1;; esac
 [ "${#digest}" -eq 64 ] || return 1
 printf '%s' "${path%/*}"
}

sha256() {
 if command -v sha256sum >/dev/null 2>&1; then
  hash=$(sha256sum) || return 1
 else
  hash=$(shasum -a 256) || return 1
 fi
 printf '%s' "${hash%% *}"
}

# The digest of the snapshot the tools publish for checkout $1: the guard checkout's wrapper,
# with $1 bound on the line after its interpreter.
published_digest() {
 wrapper_source="$guard_root/toolchain/device/remap-rustc"
 [ "$(head -n 1 "$wrapper_source")" = '#!/bin/sh' ] || return 1
 quoted=$(printf '%s\n' "$1" | sed "s/'/'\\\\''/g")
 { printf "#!/bin/sh\nEXACT_REMAP_ROOT='%s'\n" "$quoted"; tail -n +2 "$wrapper_source"; } | sha256
}

is_target_opt_out_shim() {
 case "$1" in
  "$guard_root/target/canvas-link"|"$guard_root/target/"*/canvas-link|"$guard_root/target/selector-seed"|"$guard_root/target/"*/selector-seed)
   grep -Eq '^[[:space:]]*\[[[:space:]]*package[[:space:]]*\]' "$1/Cargo.toml" \
    && ! grep -Eq '^[[:space:]]*members[[:space:]]*=' "$1/Cargo.toml" \
    && grep -Fq "path = \"$guard_root/" "$1/Cargo.toml"
   return;;
 esac
 return 1
}

find_checkout_root() {
 # A canvas host staged outside the checkout belongs to the checkout whose crates it links.
 case "$1" in
  "$guard_root"/*) ;;
  */canvas-host/canvas-link)
   crate=$(sed -n 's/.*path = "\([^"]*\)".*/\1/p' "$1/Cargo.toml" | grep -F "$guard_root/" | head -n 1)
   [ -z "$crate" ] || { find_checkout_root "$crate"; return; };;
 esac
 dir=$1
 while :; do
  if [ -f "$dir/toolchain/device/remap-rustc" ]; then
   printf '%s' "$dir"
   return 0
  fi
  if [ "$dir" != "$guard_root" ] && [ -e "$dir/.git" ]; then
   return 1
  fi
  if [ -f "$dir/Cargo.toml" ] \
   && grep -Eq '^[[:space:]]*\[[[:space:]]*workspace([[:space:]]*\]|[[:space:]]*\.)' "$dir/Cargo.toml" \
   && ! is_target_opt_out_shim "$dir"; then
   return 1
  fi
  [ "$dir" != "$guard_root" ] || return 1
  parent=${dir%/*}
  [ -n "$parent" ] || parent=/
  [ "$parent" != "$dir" ] || return 1
  dir=$parent
 done
}

check_wrapper_snapshot() {
 if [ -L "$1" ] || [ -z "$(find "$1" -prune -type f -perm 555 2>/dev/null)" ]; then
  echo 'device wrapper is not a read-only executable snapshot (mode 0555); rebuild it in the owned target directory' >&2
  return 1
 fi
 hash=$(sha256 < "$1") || return 1
 if [ "$hash" != "${1##*/remap-rustc-}" ]; then
  echo 'device wrapper SHA-256 differs from its filename; rebuild the snapshot' >&2
  return 1
 fi
 # A script named by its own digest is not enough: it must be this checkout's remapping wrapper.
 bound=
 if [ "$has_manifest_path" = 1 ]; then
  manifest_dir=${manifest_path%/*}
  [ "$manifest_dir" != "$manifest_path" ] || manifest_dir=.
  if [ -n "$manifest_path" ] && [ -d "$manifest_dir" ] && start=$(cd "$manifest_dir" 2>/dev/null && pwd -P); then
   bound=$(find_checkout_root "$start")
  fi
 else
  start=$(pwd -P) || return 1
  bound=$(find_checkout_root "$start")
 fi
 if [ -n "$bound" ] \
  && cmp -s "$bound/toolchain/device/remap-rustc" "$guard_root/toolchain/device/remap-rustc" \
  && [ "$(published_digest "$bound")" = "$hash" ]; then
  return 0
 fi
 echo 'device wrapper is not the snapshot published from toolchain/device/remap-rustc for this checkout; rebuild it' >&2
 return 1
}

# Cargo runs RUSTC_WRAPPER in place of any configured wrapper, and a workspace wrapper beside it.
check_wrapper_environment() {
 if [ "${RUSTC_WRAPPER-}" != "$1" ]; then
  echo 'RUSTC_WRAPPER does not name the admitted device wrapper; set it to the snapshot' >&2
  return 1
 fi
 if [ "${RUSTC_WORKSPACE_WRAPPER-unset}" != '' ]; then
  echo 'a workspace wrapper can run beside the device wrapper; set RUSTC_WORKSPACE_WRAPPER empty' >&2
  return 1
 fi
}

# Cargo parses a --config value as TOML, so spaced, quoted and escaped keys set the build table
# too. Only the exact spellings the tools write are read; any other value naming a wrapper or
# the build table counts as a device build with an unknown wrapper.
config_names_build() {
 case "$1" in *rustc-wrapper*) return 0;; esac
 config_key=$(printf '%s' "${1%%=*}" | tr -d " \t\"'")
 case "$config_key" in build|build.*|*\\*) return 0;; esac
 return 1
}

# The last --config to set build.rustc-wrapper wins. The device recipe sets the checkout's own
# wrapper, and any other configuration file may set one.
effective_wrapper() {
 device=0 wrapper= has_manifest_path=0 manifest_path=
 while [ "$#" -gt 0 ]; do
  case "$1" in
   --) break;;
   --manifest-path) shift; has_manifest_path=1; manifest_path=${1-}; [ "$#" -gt 0 ] && shift; continue;;
   --manifest-path=*) has_manifest_path=1; manifest_path=${1#*=}; shift; continue;;
   --config) shift; value=${1-};;
   --config=*) value=${1#*=};;
   *) shift; continue;;
  esac
  if config_names_path "$value"; then
   if [ -f "$value" ] && cmp -s "$value" "$guard_root/toolchain/device/release.toml"; then
    device=1
   fi
   wrapper=
  else
   case "$value" in
    build.rustc-wrapper=*) device=1; wrapper=$value;;
    build.build-dir=*|build.rustflags=*|'build.fingerprint="content"') ;;
    *) if config_names_build "$value"; then device=1; wrapper=; fi;;
   esac
  fi
  [ "$#" -gt 0 ] || break
  shift
 done
}

snapshot_location() {
 resolved=$(resolve_output "$1") || return 1
 own=$(resolve_output "$guard_directory") || return 1
 case "$resolved" in "$own"*) return 0;; esac
 if [ -n "${EXACT_HOURLY_PRIVATE_TARGET-}" ]; then
  private_root=$(resolve_output "$EXACT_HOURLY_PRIVATE_TARGET") && owns_output "$1"
  return
 fi
 [ "${EXACT_HOURLY_SHARED_BUILD_DIRECTORY-}" = 1 ] || return 1
 case "$resolved" in "$guard_root/target/"*) return 0;; esac
 # The target directory the row inherited, which Cargo and the tools build in.
 [ -n "${EXACT_HOURLY_SHARED_TARGET-}" ] || return 1
 shared_target=$(resolve_output "$EXACT_HOURLY_SHARED_TARGET") || return 1
 case "$resolved" in "$shared_target"*) return 0;; esac
 return 1
}

# A private row reserves the recipe in check_private_config; a shared build-directory row
# keeps its snapshot under the shared target directory or in this guard's directory.
admit_device_wrapper() {
 if ! path=$(literal_config_path "$wrapper") || ! directory=$(wrapper_snapshot_directory "$wrapper"); then
  echo 'the device recipe runs a wrapper other than a remap-rustc snapshot; configure the snapshot last' >&2
  return 1
 fi
 if ! snapshot_location "$directory"; then
  echo 'device wrapper snapshot is outside the directories this row owns' >&2
  return 1
 fi
 check_wrapper_snapshot "$path" && check_wrapper_environment "$path"
}

enforce_device_wrapper() {
 case "${1-}" in --version|-V|metadata|fmt|locate-project|config) return 0;; esac
 [ "$shared" = 1 ] || [ -n "${EXACT_HOURLY_PRIVATE_TARGET-}" ] || return 0
 effective_wrapper "$@"
 if [ "$device" = 1 ] && ! admit_device_wrapper; then
  echo 'device-wrapper-override: build the device recipe through its read-only wrapper snapshot' >&2
  exit 125
 fi
}

check_private_config() {
 if config_names_path "$1"; then
  can_read_device_recipe && checkout_release_config "$1" "$private_root"
  return
 fi
 case "$1" in
  profile.*=*) profile_assignment "$1";;
  build.build-dir=*)
   directory=$(literal_config_path "$1") && owns_build_output "$directory";;
  resolver.lockfile-path=*)
   lockfile=$(literal_config_path "$1") && [ "${lockfile##*/}" = Cargo.lock ] &&
    [ ! -L "$lockfile" ] && owns_output "${lockfile%/*}";;
  build.rustc-wrapper=*) can_read_device_recipe;;
  env.EXACT_CORE_LINKS.value=*)
   links=$(literal_config_path "$1") && [ "${links##*/}" = core-links.rs ] &&
    [ ! -L "$links" ] && product=$(resolve_output "${links%/*}") && owns_session_product "$product";;
  env.EXACT_CORE_LINKS.force=true) [ "${EXACT_HOURLY_APPLE_SESSION-}" = 1 ];;
  env.EXACT_ANDROID_PLAN.value=*|env.EXACT_ANDROID_PLAN.force=true|env.EXACT_ANDROID_PLAN.relative=false)
   [ "${EXACT_HOURLY_DEVICE_RECIPE-}" = 1 ];;
  build.rustflags=*) can_set_rustflags;;
  'build.fingerprint="content"') ;;
  *) return 1;;
 esac
}

inspect_cargo_args() {
 output_check=$1 config_check=$2 manifest_check=$3
 shift 3
 while [ "$#" -gt 0 ]; do
  option=${1%%=*}
  case "$1" in
   --) break;;
   --config|--target-dir|--artifact-dir|--out-dir|--manifest-path) shift; value=${1-};;
   --config=*|--target-dir=*|--artifact-dir=*|--out-dir=*|--manifest-path=*) value=${1#*=};;
   *) shift; continue;;
  esac
  case "$option" in
   --config) "$config_check" "$value" || return 1;;
   --target-dir|--artifact-dir|--out-dir) "$output_check" "$value" || return 1;;
   --manifest-path) "$manifest_check" "$value" || return 1;;
  esac
  [ "$#" -gt 0 ] || break
  shift
 done
}

record_checkout_path() {
 [ -n "$1" ] || return 0
 if ! resolved=$(resolve_output "$1"); then
  shared=1
  return
 fi
 case "$resolved" in "$guard_root/"*) shared=1;; esac
}

require_own_config_check() {
 if [ "${EXACT_HOURLY_GUARD_ROOT-}" = "$guard_root" ]; then shared=1; fi
}

record_build_output() {
 if literal_build_output "$1"; then
  record_checkout_path "$1"
 else
  require_own_config_check
 fi
}

record_config_output() {
 if config_names_path "$1"; then
  checkout=$(pwd -P) || return 1
  case "$inherited_private" in
   "$checkout/"*) ;;
   *) if checkout_release_config "$1"; then return 0; fi;;
  esac
  require_own_config_check
  return
 fi
 case "$1" in
  build.build-dir=*)
   if directory=$(literal_config_path "$1"); then
    record_build_output "$directory"
   else
    require_own_config_check
   fi;;
  build.rustflags=*|'build.fingerprint="content"') ;;
  build.rustc-wrapper=*)
   if directory=$(wrapper_snapshot_directory "$1"); then
    record_checkout_path "$directory"
   else
    require_own_config_check
   fi;;
  *) if ! profile_assignment "$1"; then require_own_config_check; fi;;
 esac
}

record_manifest_path() {
 case "$1" in */*) record_checkout_path "${1%/*}";; esac
}

record_carrier_output() {
 case "$1" in */Cargo.toml) ;; *) return 0;; esac
 [ -f "$1" ] && [ ! -L "$1" ] || return 0
 directory=$(resolve_output "${1%/*}") || return 1
 generation=${directory%/}
 key=${generation##*/}
 carrier=${generation%/*}
 case "$carrier" in */.exact/carrier|*/.exact/drawing) ;; *) return 0;; esac
 case "$key" in ''|*[!0-9a-f]*) return 0;; esac
 [ "${#key}" -eq 64 ] || return 0
 {
  IFS= read -r header && IFS= read -r package &&
   [ "$header" = '[package]' ] && [ "$package" = 'name = "exact-carrier"' ]
 } < "$1" || return 0
 carrier_output=$carrier/target/
}

validate_private() {
 private_root=$(resolve_output "$EXACT_HOURLY_PRIVATE_TARGET") || return 1
 carrier_output=
 if [ "${EXACT_HOURLY_CARRIER_CACHE-}" = 1 ]; then
  # A generated carrier manifest owns its sibling target, including in staged apps.
  inspect_cargo_args : : record_carrier_output "$@" || return 1
 fi
 if [ "${CARGO_TARGET_DIR-}" != "$EXACT_HOURLY_PRIVATE_TARGET" ]; then
  owns_output "${CARGO_TARGET_DIR-}" || return 1
 fi
 if [ "${CARGO_BUILD_BUILD_DIR+x}" ]; then
  owns_build_output "$CARGO_BUILD_BUILD_DIR" || return 1
 fi
 if [ "${CARGO_BUILD_TARGET_DIR+x}" ]; then
  owns_build_output "$CARGO_BUILD_TARGET_DIR" || return 1
 fi
 if [ "${CARGO_BUILD_ARTIFACT_DIR+x}" ]; then
  owns_output "$CARGO_BUILD_ARTIFACT_DIR" || return 1
 fi
 inspect_cargo_args owns_output check_private_config : "$@"
}

enforce_private() {
 if [ -n "${EXACT_HOURLY_PRIVATE_TARGET-}" ] && ! validate_private "$@"; then
  echo 'private-target-override: use a Cargo output directory owned by this row or declare shared-directory ownership' >&2
  exit 125
 fi
}
"##;

/// A row cannot silently return to shared Cargo after artifact preparation.
pub(super) struct Guard {
    directory: tempfile::TempDir,
    path: std::ffi::OsString,
    declared: bool,
    test_threads: usize,
    root: PathBuf,
    target: Option<PathBuf>,
    pub inherited_target: Option<std::ffi::OsString>,
    tools: Option<String>,
    pub shared_build_directory: bool,
    pub native_cache: bool,
    apple_session: bool,
    device_recipe: bool,
    carrier_cache: bool,
    prebuilt: Vec<String>,
    publishes: Option<String>,
    developer: Option<String>,
    pub shared_products: Vec<String>,
    pub simulator: bool,
    pub simctl_trace: Option<PathBuf>,
    reaped: bool,
    #[cfg(debug_assertions)]
    audit: PathBuf,
}
impl Guard {
    pub fn new(
        root: &Path,
        directory: &Path,
        declared: bool,
        test_threads: usize,
    ) -> Result<Self, String> {
        let physical = root.canonicalize().map_err(|e| e.to_string())?;
        let directory = tempfile::tempdir_in(directory).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(directory.path().join("groups")).map_err(|e| e.to_string())?;
        let inherited_path = std::env::var_os("PATH").unwrap_or_default();
        #[cfg(test)]
        let inherited_path = fixture_search_path(&inherited_path)?;
        let real = capture(
            root,
            &["sh", "-c", "command -v cargo"],
            &[("PATH", Path::new(&inherited_path))],
            Some(Instant::now() + HELPER_LIMIT),
        )?;
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        // Private fixture workspaces retain their own build directories and Cargo behavior.
        let audit = directory.path().join("audit");
        let log = if cfg!(debug_assertions) {
            format!("printf '%s\\n' \"$event\" >> {}", quote(&audit.to_string_lossy()))
        } else {
            ":".into()
        };
        let script = format!(
            r#"#!/bin/sh
inherited_private=${{EXACT_HOURLY_PRIVATE_TARGET-}}
guard_root={}
guard_directory={}
{PRIVATE_CARGO}
case "$(pwd -P)/" in "$guard_root"/*) shared=1;; *) shared=0;; esac
if [ "$shared" = 0 ] && [ -n "$inherited_private" ] && [ "${{EXACT_HOURLY_GUARD_ROOT-}}" = "$guard_root" ]; then
 if [ "${{CARGO_TARGET_DIR-}}" = "$inherited_private" ]; then unset CARGO_TARGET_DIR; fi
 unset EXACT_HOURLY_PRIVATE_TARGET
fi
if [ "$shared" = 0 ]; then
 for output in "${{CARGO_TARGET_DIR-}}" "${{CARGO_BUILD_ARTIFACT_DIR-}}"; do
  record_checkout_path "$output"
 done
 if [ "${{CARGO_BUILD_BUILD_DIR+x}}" ]; then record_build_output "$CARGO_BUILD_BUILD_DIR"; fi
 if [ "${{CARGO_BUILD_TARGET_DIR+x}}" ]; then record_build_output "$CARGO_BUILD_TARGET_DIR"; fi
 inspect_cargo_args record_checkout_path record_config_output record_manifest_path "$@"
fi
if [ "$shared" = 1 ] && [ -n "$inherited_private" ]; then
 export EXACT_HOURLY_PRIVATE_TARGET="$inherited_private"
 if [ -z "${{CARGO_TARGET_DIR-}}" ]; then export CARGO_TARGET_DIR="$inherited_private"; fi
fi
case "$1" in --version|-V|metadata|fmt|locate-project) shared=0;; esac
if [ "$shared" = 1 ]; then
 event=build
 if [ {} != 1 ]; then event=denied; fi
 {log}
 if [ "$event" = denied ] && [ -z "${{EXACT_HOURLY_PRIVATE_TARGET-}}" ]; then
  export CARGO_TARGET_DIR={}
  if [ "${{EXACT_HOURLY_SHARED_BUILD_DIRECTORY-}}" != 1 ]; then
   EXACT_HOURLY_PRIVATE_TARGET="$CARGO_TARGET_DIR"
  fi
 fi
fi
if [ "$shared" = 1 ] || [ "${{EXACT_HOURLY_GUARD_ROOT-}}" = "$guard_root" ]; then
 enforce_private "$@"
 enforce_device_wrapper "$@"
fi
exec {} "$@"
"#,
            quote(&physical.to_string_lossy()),
            quote(&directory.path().to_string_lossy()),
            u8::from(declared),
            quote(&directory.path().join("target").to_string_lossy()),
            quote(real.trim()),
        );
        let write_exec = |path: &Path, body: &str| -> Result<(), String> {
            std::fs::write(path, body).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .map_err(|e| e.to_string())?;
            Ok(())
        };
        write_exec(&directory.path().join("cargo"), &script)?;
        #[cfg(target_os = "macos")]
        {
            let path = quote(inherited_path.to_str().ok_or("PATH is not UTF-8")?);
            let script = format!(
                r#"#!/bin/sh
case "${{1-}}:${{2-}}" in
 simctl:create|simctl:boot)
  if [ "${{EXACT_HOURLY_SIMULATOR-}}" != 1 ]; then
   echo "simulator-unreserved: declare simulator for this row before calling simctl $2" >&2
   exit 125
  fi ;;
esac
if [ "${{1-}}" = simctl ] && [ -n "${{EXACT_HOURLY_TRACE_SIMCTL-}}" ]; then
 printf '%s %s\n' "${{2-}}" "${{3-}}" >> "$EXACT_HOURLY_TRACE_SIMCTL" || exit 125
fi
export PATH={path}
exec xcrun "$@"
"#
            );
            write_exec(&directory.path().join("xcrun"), &script)?;
        }
        let path = std::env::join_paths(
            std::iter::once(directory.path().to_path_buf())
                .chain(std::env::split_paths(&inherited_path)),
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            directory,
            path,
            declared,
            test_threads,
            root: physical,
            target: None,
            inherited_target: std::env::var_os("CARGO_TARGET_DIR"),
            tools: None,
            shared_build_directory: false,
            native_cache: false,
            apple_session: false,
            device_recipe: false,
            carrier_cache: false,
            developer: None,
            prebuilt: vec![],
            publishes: None,
            shared_products: vec![],
            simulator: false,
            simctl_trace: None,
            reaped: false,
            #[cfg(debug_assertions)]
            audit,
        })
    }
    pub fn own_target(&mut self, target: &Path) {
        self.target = Some(target.into());
    }
    pub fn catalogues(&mut self, unit: &crate::units::Unit) -> Result<(), String> {
        self.prebuilt = unit.prebuilt.clone();
        self.publishes = unit.publishes.clone();
        // DEVELOPER_DIR keys Apple archives. A reader that resolves the default Xcode
        // before launching a child must see the same key as the publisher.
        if cfg!(target_os = "macos")
            && self.prebuilt.iter().chain(&self.publishes).any(|r| r.starts_with("cache:apple-"))
            && std::env::var_os("DEVELOPER_DIR").is_none_or(|s| s.is_empty())
        {
            let selected = capture(
                &self.root,
                &["/usr/bin/xcode-select", "-p"],
                &[],
                Some(Instant::now() + HELPER_LIMIT),
            )?;
            self.developer = Some(selected.trim_end().to_owned());
        }
        Ok(())
    }
    pub fn reserve_caches(&mut self, unit: Option<&crate::units::Unit>, resources: &[String]) {
        self.native_cache = unit.is_some_and(|unit| {
            unit.exclusive.iter().any(|r| r.starts_with("cache:apple-") || r == "cache:carrier")
        });
        self.device_recipe =
            unit.is_some_and(|unit| unit.exclusive.iter().any(|r| r == "build:android-tool-apk"));
        self.carrier_cache = resources.iter().any(|r| r == "cache:carrier");
        self.apple_session = self.declared
            && resources
                .iter()
                .any(|r| matches!(r.as_str(), "cache:apple-session" | "build:apple-session"));
    }
    /// Whether `text` is a root-workspace `cargo build` that `Guard::prepare` runs through
    /// `Plan::build` inside the wrapper's private target directory rather than a shared shell step.
    pub(crate) fn is_private_workspace_build(text: &str) -> bool {
        parse(text).is_some_and(|c| c.words[1] == "build" && c.manifest.is_none())
    }
    pub fn prepare(&mut self, text: &str, deadline: Instant) -> Result<Output, PhaseError> {
        if Self::is_private_workspace_build(text) {
            let start = Instant::now();
            let target = self.target.as_deref();
            let plan =
                Plan::build(&self.root, text, self.directory.path(), deadline, (target, None))?;
            self.tools = Some(serde_json::to_string(&plan.binaries).map_err(|e| e.to_string())?);
            Ok(Output {
                success: true,
                code: Some(0),
                elapsed_ms: start.elapsed().as_millis() as u64,
                cpu_ms: plan.build_cpu,
                ..Output::default()
            })
        } else {
            PhaseError::output(self.shell(text, deadline)?)
        }
    }
    fn environment(&self, command: &mut Command) {
        if let Some(developer) = &self.developer {
            command.env("DEVELOPER_DIR", developer);
        }
        command.env_remove("EXACT_HOURLY_TRACE_SIMCTL");
        if let Some(path) = &self.simctl_trace {
            command.env("EXACT_HOURLY_TRACE_SIMCTL", path);
        }
        command.env("EXACT_HOURLY_GUARD_ROOT", &self.root);
        command.env_remove("EXACT_HOURLY_SHARED_TARGET");
        // A row creates and deletes its own device; a borrowed one would be shared by every
        // row the simulator pool admits beside it.
        command.env_remove("EXACT_TEST_BOOTED_SIMULATOR");
        if std::env::var_os(crate::process::HOURLY_CHILD_GROUPS).is_none() {
            command.env(crate::process::HOURLY_CHILD_GROUPS, self.directory.path().join("groups"));
        }
        if self.target.is_none() && std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").is_some() {
            command.env_remove("CARGO_TARGET_DIR").env_remove("EXACT_HOURLY_PRIVATE_TARGET");
        } else if self.shared_build_directory && self.target.is_none() {
            if let Some(target) = self.inherited_target.as_deref() {
                command.env("EXACT_HOURLY_SHARED_TARGET", target);
            }
        }
        let flag = |b: bool| if b { "1" } else { "0" };
        command
            .env("EXACT_HOURLY_NATIVE_CACHE", flag(self.native_cache))
            .env("EXACT_HOURLY_APPLE_SESSION", flag(self.apple_session))
            .env("EXACT_HOURLY_DEVICE_RECIPE", flag(self.device_recipe))
            .env("EXACT_HOURLY_CARRIER_CACHE", flag(self.carrier_cache))
            .env("EXACT_HOURLY_SHARED_BUILD_DIRECTORY", flag(self.shared_build_directory))
            .env("EXACT_HOURLY_PREBUILT", self.prebuilt.join(" "))
            .env("EXACT_HOURLY_PUBLISHES", self.publishes.as_deref().unwrap_or(""))
            .env("EXACT_HOURLY_SIMULATOR", flag(self.simulator))
            .env("EXACT_HOURLY_SWIFT_CACHE", self.directory.path().join("swift-cache"))
            .env("EXACT_HOURLY_PRODUCTS", self.directory.path().join("products"))
            .env("EXACT_HOURLY_SHARED_PRODUCTS", self.shared_products.join(" "))
            .env_remove("EXACT_TEST_TOOLS")
            .envs(self.tools.as_ref().map(|tools| ("EXACT_TEST_TOOLS", tools)))
            .env("RUST_TEST_THREADS", self.test_threads.to_string())
            .env("PATH", &self.path)
            .env("CARGO", self.directory.path().join("cargo"))
            .env("EXACT_HOURLY_BUILD_DECLARED", flag(self.declared));
        if let Some(target) = &self.target {
            command.env("CARGO_TARGET_DIR", target).env("EXACT_HOURLY_PRIVATE_TARGET", target);
        }
    }
    pub fn directory(&self) -> &Path {
        self.directory.path()
    }
    #[cfg(debug_assertions)]
    pub fn counts(&self) -> (u64, u64) {
        let text = std::fs::read_to_string(&self.audit).unwrap_or_default();
        (
            text.lines().filter(|l| *l == "build").count() as u64,
            text.lines().filter(|l| *l == "denied").count() as u64,
        )
    }
    pub fn shell(&self, text: &str, deadline: Instant) -> Result<Output, String> {
        let output = program(self.shell_command(text), deadline);
        crate::process::reap_child_groups(&self.directory.path().join("groups"))?;
        output
    }
    pub(super) fn finish(mut self) -> Result<(), String> {
        self.reaped = true;
        crate::process::reap_child_groups(&self.directory.path().join("groups"))
    }
    pub(super) fn shell_command(&self, text: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", text]).current_dir(&self.root);
        self.environment(&mut command);
        command
    }
}

/// Copies `executable` into `directory` for a later run.
///
/// Linux refuses to run a file that any process holds open for writing. A child that another
/// worker forks while this process writes the copy inherits that handle until it execs, so
/// `install` replaces the reserved file with one that only it has written.
fn snapshot(
    executable: &Path,
    directory: &Path,
    deadline: Instant,
) -> Result<tempfile::TempPath, PhaseError> {
    let snapshot =
        tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?.into_temp_path();
    let [from, to] = [executable, &*snapshot].map(Path::to_str);
    let (from, to) = from.zip(to).ok_or("test program path is not UTF-8")?;
    capture_before(directory, &["install", "-m", "755", "--", from, to], deadline)?;
    Ok(snapshot)
}

impl Drop for Guard {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = crate::process::reap_child_groups(&self.directory.path().join("groups"));
        }
    }
}

#[cfg(test)]
fn fixture_search_path(path: &std::ffi::OsStr) -> Result<std::ffi::OsString, String> {
    // Fixture commands already clear inherited exports but retain PATH for tool discovery.
    let parent_cargo =
        std::env::var_os("EXACT_HOURLY_GUARD_ROOT").and_then(|_| std::env::var_os("CARGO"));
    let parent_guard = parent_cargo.as_deref().and_then(|cargo| Path::new(cargo).parent());
    std::env::join_paths(
        std::env::split_paths(path).filter(|entry| Some(entry.as_path()) != parent_guard),
    )
    .map_err(|error| error.to_string())
}
