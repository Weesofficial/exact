//! Relocatable, app-independent Swift and core objects for local module development.
use super::*;
use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest};
use std::cell::RefCell;

const FILES: &[&str] = &[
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

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Index {
    abi: u32,
    commit: String,
    target: String,
    files: BTreeMap<String, String>,
}

impl Index {
    fn read(dir: &Path, manifest: &HostPackManifest) -> Result<Self> {
        let mut files = BTreeMap::new();
        for name in FILES {
            let path = dir.join(name);
            let bytes =
                exact_apple_stamp::fs_confined::read_no_follow(&path).map_err(|e| e.to_string())?;
            files.insert(name.to_string(), sha256_hex(&bytes));
        }
        Ok(Self {
            abi: 1,
            commit: manifest.commit.clone(),
            target: manifest.target.clone(),
            files,
        })
    }
}

pub(super) fn pack(out: &Path, manifest: &HostPackManifest, simulator: bool) -> Result<()> {
    let dir = out.join("apple/modules");
    // Exercise both directions of the registration ABI. The sample's providers,
    // registration, resources and plan are never part of the published kit.
    build_at(
        Options::release(simulator),
        ("module-host", &root().join("apps/frame/app.contract")),
        false,
        false,
        None,
        BuildAction::ModuleHost(&dir),
        None,
    )?;
    let index = Index::read(&dir, manifest)?;
    fs::write(dir.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}

pub(super) fn export(out: &Path, session: &Path, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for name in FILES {
        let source = if *name == "libExactSession.a" {
            session.to_owned()
        } else {
            out.join(name)
        };
        fs::copy(&source, dir.join(name)).map_err(|e| format!("{}: {e}", source.display()))?;
    }
    Ok(())
}

use crate::run_in;
use exact_apple_stamp::{
    fs_confined::{join_confined, read_no_follow},
    stamp::LinkInput,
    SdkTarget, StampError,
};

fn checked_dir(root: &Path, host: &HostPackManifest) -> Result<(PathBuf, Index)> {
    let dir = join_confined(root, Path::new("apple/modules")).map_err(|e| e.to_string())?;
    let bytes = read_no_follow(&dir.join("index.json")).map_err(|_| {
        "this iOS development host has no module SDK; install a toolchain with local Swift module support"
    })?;
    let expected: Index = serde_json::from_slice(&bytes)?;
    reject_if!(Index::read(&dir, host)? != expected =>
        "module SDK target, revision, ABI or file digest differs from the selected host; reinstall the matching iOS part");
    for entry in fs::read_dir(&dir)? {
        let name = entry?.file_name();
        reject_if!(name != "index.json"
            && !expected.files.contains_key(name.to_string_lossy().as_ref()) =>
            "unexpected module SDK input {name:?}");
    }
    Ok((dir, expected))
}

type Inputs = Vec<(String, String)>;

/// A single pre-signing executable, private to one interactive launcher.
/// The launcher fixes the compiler options and environment for the run.
#[derive(Default)]
pub struct SimulatorLink {
    previous: RefCell<Option<(Inputs, Vec<u8>)>>,
}

impl SimulatorLink {
    pub fn link(&self, input: LinkInput<'_>) -> std::result::Result<(), StampError> {
        resident::check_unlinked(input.plan, false)
            .and_then(|()| link_app(input, Some(self)))
            .map_err(|e| StampError::new("stamp.module-link", e.to_string()))
    }

    fn restore(&self, inputs: &Inputs, executable: &Path) -> Result<bool> {
        let previous = self.previous.borrow();
        let Some((old, bytes)) = previous.as_ref() else {
            eprintln!("exact dev (iOS): linking Swift modules without a cached executable");
            return Ok(false);
        };
        let common = inputs.iter().zip(old).take_while(|(a, b)| a == b).count();
        let longer = if old.len() > inputs.len() {
            old
        } else {
            inputs
        };
        if let Some((name, _)) = longer.get(common) {
            eprintln!("exact dev (iOS): relinking because {name} changed");
            return Ok(false);
        }
        exact_apple_stamp::fs_confined::write_file_mode(executable, bytes, true)
            .map_err(|e| e.to_string())?;
        eprintln!("exact dev (iOS): reusing the linked simulator executable");
        Ok(true)
    }
}

pub fn link(input: LinkInput<'_>) -> std::result::Result<(), StampError> {
    link_app(input, None).map_err(|e| StampError::new("stamp.module-link", e.to_string()))
}

fn link_app(input: LinkInput<'_>, reuse: Option<&SimulatorLink>) -> Result<()> {
    let LinkInput {
        request,
        host,
        plan,
        manifest,
        bundle,
        plist,
        entitlements,
    } = input;
    let simulator = request.sdk == SdkTarget::Simulator;
    let app = request.app_dir;
    let (dir, index) = checked_dir(request.host_pack_dir, host)?;
    crate::admit::admit_ios_plan(plan, app, false).map_err(|errs| {
        errs.into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    reject_if!(crate::selection::needs_tier2_text(plan) =>
        "the installed module host cannot present Tier-2 text");
    let mut packages = native_views::local::ios(plan, app)?;
    if packages.receipt.is_none() {
        use exact_module_schema::{local, Target};
        let record = local::inspect(app, plan, Target::Ios)?;
        packages.receipt = Some(serde_json::to_vec_pretty(&record)?);
    }
    let (triple, minimum) = swift_link::deployment_target(simulator, Some(manifest))?;
    plist.minimum_os = minimum;
    packages.apply_plist(plist);
    let work = bundle
        .parent()
        .ok_or("missing staging directory")?
        .join("swift");
    let cache = app.join(".exact/ios-cache").join(request.sdk.as_str());
    let (_, sdk_name, _) = catalogue::names(simulator);
    let sdk = run_in(
        app,
        "xcrun",
        &strings(&["--sdk", sdk_name, "--show-sdk-path"]),
    )?;
    let ctx = native_views::local::Build {
        out: &work,
        cache: &cache,
        resources: bundle,
        sdk: &sdk,
        sdk_name,
        triple: &triple,
        has_exact_modules: exact_apple_stamp::clipboard_writer(plan, &manifest.json)?,
    };
    let executable = bundle.join(&plist.executable_name);
    let reuse = reuse.filter(|_| simulator);
    let mut pending = None;
    if let Some(cache) = reuse {
        if let Some(mut inputs) = packages.simulator_inputs(app, &work)? {
            let query = |args: &[&str]| {
                let mut command = strings(&["--sdk", sdk_name]);
                command.extend(strings(args));
                run_in(app, "xcrun", &command)
            };
            let linker = query(&["--find", "ld"])?;
            inputs.extend([
                ("app name".into(), plist.executable_name.clone()),
                ("iOS deployment target".into(), triple.clone()),
                ("simulator entitlements".into(), entitlements.plist(true)),
                (
                    "module receipt".into(),
                    sha256_hex(packages.receipt.as_ref().unwrap()),
                ),
                (
                    "module SDK".into(),
                    sha256_hex(&serde_json::to_vec(&index)?),
                ),
                ("simulator SDK".into(), sdk.clone()),
                ("SDK build".into(), query(&["--show-sdk-build-version"])?),
                ("Swift compiler".into(), query(&["--find", "swiftc"])?),
                ("Swift version".into(), query(&["swiftc", "--version"])?),
                (
                    "SDK settings".into(),
                    sha256_hex(&fs::read(Path::new(&sdk).join("SDKSettings.json"))?),
                ),
                ("linker".into(), sha256_hex(&fs::read(linker)?)),
            ]);
            if cache.restore(&inputs, &executable)? {
                packages.write_receipt(&ctx)?;
                fs::remove_dir_all(&work)?;
                return Ok(());
            }
            pending = Some(inputs);
        } else {
            eprintln!("exact dev (iOS): relinking Swift modules with external inputs");
        }
    }
    let mut args = strings(&[
        "--sdk", sdk_name, "swiftc", "-sdk", &sdk, "-target", &triple,
    ]);
    let provider_args = packages.attach_installed(&ctx, &dir).map_err(|error| {
        let snapshot = work.join("inputs");
        let original = app.display().to_string();
        let error = error.replace(&snapshot.display().to_string(), &original);
        // The compiler command uses ./path and Swift drops ./ from file locations.
        if let Ok(relative) = snapshot.strip_prefix(std::env::current_dir().unwrap_or_default()) {
            return error
                .replace(&format!("./{}", relative.display()), &original)
                .replace(&relative.display().to_string(), &original);
        }
        error
    })?;
    args.extend(provider_args);
    for name in FILES
        .iter()
        .filter(|file| file.ends_with(".a") || file.ends_with(".o"))
    {
        args.push(dir.join(name).display().to_string());
    }
    args.extend(frameworks(false, false));
    args.push("-liconv".into());
    args.extend(swift_args(
        "-Xlinker",
        [
            "-dead_strip",
            "-unexported_symbol",
            "_exact_links_create_deferred",
        ],
    ));
    if simulator {
        args.extend(strings(&["-Xlinker", "-objc_stubs_small"]));
    }
    let sections = swift_link::entitle_simulator(&mut args, bundle, simulator, entitlements)?;
    args.extend(["-o".into(), executable.display().to_string()]);
    run_in(app, "xcrun", &args)?;
    sections.remove()?;
    if !simulator {
        compile_icon(manifest, app, &ctx, plist)?;
    }
    fs::remove_dir_all(&work)?;
    if let Some(cache) = reuse {
        cache.previous.replace(match pending {
            Some(inputs) => Some((inputs, fs::read(executable)?)),
            None => None,
        });
    }
    Ok(())
}

pub(super) fn compile_icon(
    manifest: &contract::Manifest,
    app: &Path,
    build: &native_views::local::Build<'_>,
    plist: &mut exact_apple_stamp::plist::PlistOptions,
) -> Result<()> {
    // Only an explicitly declared full-size PNG is an input to the asset
    // compiler. Smaller development icons keep the portable plist path.
    let Some(src) = manifest.json["icons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|icon| icon["sizes"] == "1024x1024")
        .filter_map(|icon| icon["src"].as_str())
        .find(|s| s.to_ascii_lowercase().ends_with(".png"))
    else {
        return Ok(());
    };
    let source = join_confined(app, Path::new(src)).map_err(|e| e.to_string())?;
    let staging = tempfile::tempdir_in(build.out)?;
    let catalog = staging.path().join("Assets.xcassets");
    let icons = catalog.join("AppIcon.appiconset");
    fs::create_dir_all(&icons)?;
    let png = read_no_follow(&source).map_err(|e| e.to_string())?;
    fs::write(icons.join("Icon.png"), png)?;
    let metadata = serde_json::json!({
        "images":[{"filename":"Icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],
        "info":{"author":"xcode","version":1}
    });
    fs::write(icons.join("Contents.json"), metadata.to_string())?;
    let compiled = staging.path().join("compiled");
    fs::create_dir(&compiled)?;
    let mut args = icon_args(build.sdk_name, &plist.minimum_os, &plist.device_family);
    args.extend(strings(&[
        &catalog.display().to_string(),
        "--compile",
        &compiled.display().to_string(),
        "--output-partial-info-plist",
        &staging.path().join("icons.plist").display().to_string(),
    ]));
    run_in(app, "xcrun", &args)?;
    reject_if!(!compiled.join("Assets.car").is_file() =>
        "asset compiler did not produce an app icon catalogue");
    for file in fs::read_dir(compiled)? {
        let file = file?;
        let dest = build.resources.join(file.file_name());
        reject_if!(dest.exists() => "app icon would replace {}", dest.display());
        fs::rename(file.path(), dest)?;
    }
    plist.asset_icon = Some("AppIcon".into());
    Ok(())
}

fn icon_args(sdk_name: &str, minimum_os: &str, families: &[u8]) -> Vec<String> {
    let mut args = strings(&[
        "actool",
        "--compress-pngs",
        "--platform",
        sdk_name,
        "--minimum-deployment-target",
        minimum_os,
        "--app-icon",
        "AppIcon",
    ]);
    for family in families {
        args.extend(strings(&[
            "--target-device",
            if *family == 2 { "ipad" } else { "iphone" },
        ]));
    }
    args
}

/// Keep the .app and the AppDrop payload from the same staged publication.
pub fn archive(bundle: &Path, output: &Path) -> std::result::Result<(), StampError> {
    let folder = bundle
        .parent()
        .ok_or_else(|| StampError::new("stamp.archive", "missing staging directory"))?;
    let payload = folder.join("Payload");
    let staged = payload.join(bundle.file_name().unwrap());
    let io = |e: std::io::Error| StampError::new("stamp.archive", e.to_string());
    fs::create_dir(&payload).map_err(io)?;
    fs::rename(bundle, &staged).map_err(io)?;
    run_in(
        folder,
        "/usr/bin/ditto",
        &strings(&[
            "-c",
            "-k",
            "--norsrc",
            "--keepParent",
            "Payload",
            &output.display().to_string(),
        ]),
    )
    .map_err(|e| StampError::new("stamp.archive", e.to_string()))?;
    fs::rename(&staged, bundle).map_err(io)?;
    fs::remove_dir(payload).map_err(io)
}

#[cfg(test)]
#[path = "module_pack_tests.rs"]
mod tests;
