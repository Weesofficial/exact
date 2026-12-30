//! Local signing for iOS development bundles (LLP 1242 D3).

use exact_apple_stamp::{
    fs_confined::{ios_template_entry, reserved_ios_entry},
    plist::Entitlements,
    stamp::{nested_code, SignBundle},
    SdkTarget, StampError,
};
use exact_op::Request;
use serde_json::{json, Value};

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) const SIGNER_VARIABLE: &str = "EXACT_IOS_SIGNER";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signer {
    Codesign(PathBuf),
    Rcodesign(PathBuf),
}

impl Signer {
    pub(crate) fn codesign() -> Self {
        Self::Codesign("/usr/bin/codesign".into())
    }

    pub(crate) fn command(&self, bundle: &Path) -> Command {
        let (program, args): (&Path, &[&str]) = match self {
            Self::Codesign(path) => (path, &["--force", "--sign", "-"]),
            Self::Rcodesign(path) => (path, &["sign"]),
        };
        let mut command = if cfg!(target_os = "macos") {
            crate::tool_command(program)
        } else {
            Command::new(program)
        };
        command.args(args).arg(bundle);
        command
    }

    pub fn sign(&self, bundle: &Path) -> Result<(), String> {
        let mut command = self.command(bundle);
        // The CLI owns both streams for its result and build events.
        let result = command.output();
        let program = Path::new(command.get_program()).display();
        let output = result.map_err(|e| format!("cannot start {program}: {e}"))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr);
            let message = format!("{program} failed ({})\n{detail}", output.status);
            return Err(message.trim_end().to_owned());
        }
        reject_if!(!bundle.join("_CodeSignature/CodeResources").is_file() =>
            format!("{program} left the bundle without _CodeSignature/CodeResources"));
        Ok(())
    }
}

pub fn check_inputs(request: &Request) -> Result<(), &'static str> {
    let arg = |key| request.string(key);
    let identity = arg("sign-identity");
    let profiles = request.strings("provisioning-profile");
    if request.host == Some("macos") && arg("device").is_none() && !profiles.is_empty() {
        return_if!(!request.flag("release") || request.flag("unsigned")
            || identity.is_none_or(|id| matches!(id.trim(), "" | "-"))
            || profiles.len() != 1 || profiles[0].trim().is_empty()
            || !matches!(arg("profile").unwrap_or("direct"), "direct" | "app-store") =>
            Err("Use one --provisioning-profile with --sign-identity and without --unsigned for a direct or app-store macOS release."));
        return Ok(());
    }
    let ios_only = !profiles.is_empty() || arg("device").is_some();
    return_if!(!ios_only && (identity.is_none() || request.host == Some("macos")) => Ok(()));
    let incompatible = ["release", "plan", "unsigned", "allow-unpinned-host-pack"];
    if request.host != Some("ios")
        || SdkTarget::parse(arg("sdk").unwrap_or("device")) != Ok(SdkTarget::Device)
        || arg("profile").unwrap_or("direct") != "direct"
        || incompatible.iter().any(|key| request.flag(key))
        || arg("store-input").is_some()
        || arg("expect").is_some()
    {
        return Err("Use development signing only with exact build ios --sdk device --profile direct. Omit --unsigned, --release, --plan, unpinned hosts and store inputs.");
    }
    check_development(request)
}

pub fn check_development(request: &Request) -> Result<(), &'static str> {
    let identity = request.string("sign-identity");
    let profiles = request.strings("provisioning-profile");
    return_if!(identity.is_none_or(|id| matches!(id.trim(), "" | "-")) =>
        Err("Supply --sign-identity with the development certificate fingerprint."));
    return_if!(profiles.is_empty() || profiles.iter().any(|p| p.trim().is_empty()) =>
        Err("Supply --provisioning-profile with the development profile path."));
    Ok(())
}

fn refused(message: impl Into<String>) -> StampError {
    StampError::new("stamp.signing", message)
}

pub fn simulator(module_link: bool) -> Result<Box<SignBundle>, StampError> {
    let signer = if cfg!(target_os = "macos") {
        Signer::codesign()
    } else {
        let configured = std::env::var_os(SIGNER_VARIABLE);
        resolve(configured, std::env::var_os("PATH").as_deref()).map_err(refused)?
    };
    Ok(Box::new(move |bundle, _| {
        if module_link {
            crate::build::native_views::sign_frameworks(bundle, "-", false).map_err(refused)?;
        }
        signer.sign(bundle).map_err(refused)
    }))
}

pub fn ios_output(request: &Request, sdk: SdkTarget) -> PathBuf {
    let destination = if request.string("sign-identity").is_some() {
        "device-signed"
    } else {
        sdk.as_str()
    };
    request
        .string("out")
        .map(|p| request.cwd.join(p))
        .unwrap_or_else(|| request.cwd.join(".exact/build/ios").join(destination))
}

#[derive(serde::Serialize)]
pub struct Extension {
    pub(crate) executable: String,
    pub(crate) entitlements: Entitlements,
}

pub type Extensions = BTreeMap<PathBuf, Extension>;

pub fn prepare(
    request: &Request,
    sdk: SdkTarget,
    module_link: bool,
    out: &Path,
    (entitlements, extensions): (&Entitlements, Extensions),
    verify: fn(&Path, bool) -> bool,
    driver: impl Fn() -> Command + 'static,
) -> Result<Box<SignBundle>, StampError> {
    if sdk == SdkTarget::Simulator {
        return simulator(module_link);
    }
    let development = move |input| run_driver(driver(), input);
    let snapshot = development(json!({
        "identity": request.string("sign-identity"),
        "profiles": request.strings("provisioning-profile").iter().map(|p| request.cwd.join(p)).collect::<Vec<_>>(),
        "extensions": extensions,
        "device": request.string("device"),
        "required": entitlements,
        "out": out,
        "unsigned": request.cwd.join(".exact/build/ios/device"),
    }))?;
    Ok(Box::new(move |bundle, executable| {
        let frameworks = if module_link {
            nested_code(bundle)?
        } else {
            Vec::new()
        };
        unsigned_bundle(bundle, executable, &frameworks, &extensions, verify)
            .map_err(|e| refused(e.to_string()))?;
        let verified = development(json!({
            "bundle": bundle, "frameworks": frameworks, "snapshot": snapshot
        }))?;
        reject_if!(verified != true => refused("signature readback failed"));
        Ok(())
    }))
}

/// Pin the certificate whose name determines whether the build can be notarized.
pub fn mac_identity(identity: &str, profile: Option<&Path>) -> Result<(String, bool), String> {
    let value = run_driver(
        development_driver(),
        json!({"mac_identity":identity,"profile":profile}),
    )
    .map_err(|e| e.to_string())?;
    serde_json::from_value(value).map_err(|_| "Missing Mac signing identity".into())
}

/// Embed only the bytes that authorized the staged Mac app and pin codesign to the matched leaf.
pub fn mac_profile(
    driver: Command,
    profile: &Path,
    identity: &str,
    identifier: &str,
    plan: &Path,
    contents: &Path,
) -> Result<String, String> {
    let result = run_driver(
        driver,
        serde_json::json!({
            "profile": profile, "identity": identity, "identifier": identifier,
            "plan": plan, "contents": contents,
        }),
    )
    .map_err(|e| e.to_string())?;
    result
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "Missing Mac signing identity".into())
}

pub fn development_driver() -> Command {
    let mut command = Command::new("/usr/bin/python3");
    command.args(["-I", "-S", "-c", include_str!("development.py")]);
    command
}

// Keep the validated bytes in memory across linking. The child never receives
// signing inputs on its command line or inherits the CLI's output streams.
fn run_driver(mut command: Command, input: Value) -> Result<Value, StampError> {
    let failure = || refused("signer: check the Xcode command line tools");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failure())?;
    let sent = serde_json::to_writer(child.stdin.take().unwrap(), &input);
    let output = child.wait_with_output().map_err(|_| failure())?;
    reject_if!(sent.is_err() || !output.status.success() => failure());
    let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| failure())?;
    if let Some(reason) = value["refused"].as_str() {
        return Err(refused(reason));
    }
    Ok(value)
}

fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

pub(crate) fn resolve(
    configured: Option<OsString>,
    path: Option<&OsStr>,
) -> Result<Signer, String> {
    if let Some(value) = configured.filter(|value| !value.is_empty()) {
        // A bare filename must run the same file we checked, even if PATH has another copy.
        let program = std::path::absolute(value).map_err(|e| format!("{SIGNER_VARIABLE}: {e}"))?;
        reject_if!(!executable(&program) =>
            format!("{SIGNER_VARIABLE} points at {}, which is not an executable file", program.display()));
        return Ok(if program.file_name() == Some(OsStr::new("codesign")) {
            Signer::Codesign(program)
        } else {
            Signer::Rcodesign(program)
        });
    }
    std::env::split_paths(path.unwrap_or_default())
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join("rcodesign"))
        .find(|candidate| executable(candidate))
        .map(Signer::Rcodesign)
        .ok_or_else(|| {
            format!("No rcodesign on PATH. Set {SIGNER_VARIABLE} to its path or pass `--unsigned`.")
        })
}

/// Require one binary per app, declared extension and framework, and each Swift runtime library.
/// Inspect resource headers even if the mode is 0644.
fn unsigned_bundle(
    root: &Path,
    executable: &str,
    frameworks: &[PathBuf],
    extensions: &Extensions,
    verify: fn(&Path, bool) -> bool,
) -> std::io::Result<()> {
    let invalid = || {
        std::io::Error::other("bundle: supply only unsigned iOS code and its listed nested code")
    };
    let mut pending = vec![root.to_owned()];
    let mut code = std::collections::BTreeSet::from([root.join(executable)]);
    for path in frameworks {
        let mut binary = root.join(path);
        if path.extension().is_some_and(|ext| ext == "framework") {
            binary.push(path.file_stem().unwrap());
        }
        code.insert(binary);
    }
    for (path, extension) in extensions {
        code.insert(root.join(path).join(&extension.executable));
    }
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap();
            let allowed = match frameworks.iter().find(|p| relative.starts_with(p)) {
                Some(framework) => relative == framework || !reserved_ios_entry(&entry.file_name()),
                None if extensions.contains_key(relative) => kind.is_dir(),
                None => {
                    let inside = extensions
                        .keys()
                        .find_map(|p| relative.strip_prefix(p).ok());
                    ios_template_entry(inside.unwrap_or(relative), kind.is_dir(), true)
                }
            };
            reject_if!(!allowed => std::io::Error::other(format!(
                "Remove `{}` from the bundle before signing", relative.display()
            )));
            if kind.is_dir() {
                pending.push(path);
            } else if !kind.is_file() || !verify(&path, code.remove(&path)) {
                return Err(invalid());
            }
        }
    }
    reject_if!(!code.is_empty() => invalid());
    Ok(())
}

#[cfg(test)]
#[path = "sign_tests.rs"]
mod tests;
