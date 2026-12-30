//! Compile a program for an app with Rust queries or modules (LLP 1271.008) or with the uniform
//! renderer (LLP 1172.023.007 D19).
use crate::ops::providers::{quoted, sdk_identity, uniform, Sdk, Stage, UNIFORM_FLAGS};
use exact_module_schema::{codegen, local, Target};
use exact_plan::Plan;
use exact_windows_api as api;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The program's name in a build's report.
pub(super) const PROGRAM: &str = "exact-windows-provider";

struct Msvc {
    clang: &'static str,
    component: &'static str,
}

fn msvc(arch: &str) -> Msvc {
    match arch {
        "aarch64" => Msvc {
            clang: "CC_aarch64_pc_windows_msvc",
            component: "Microsoft.VisualStudio.Component.VC.Tools.ARM64",
        },
        _ => Msvc {
            clang: "CC_x86_64_pc_windows_msvc",
            component: "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        },
    }
}

/// Where the C++ compiler and the linker come from.
pub(in crate::ops) const CPP: &str = "\"Desktop development with C++\" (on Arm, include the ARM64 build tools) from https://visualstudio.microsoft.com/visual-cpp-build-tools/";

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_windows_app::modules::Package;
pub fn package() -> Result<Package, String> {
    Package::linked(include_bytes!("schema.json"), || Box::new(api::Provider::default()))
}
"#;

const IMAGE: &str = "src/clipboard.json";

const MANIFEST: &str = r#"
[workspace]
resolver = "2"

[package]
name = "exact-windows-provider"
version = "0.1.0"
edition = "2021"
publish = false
build = BUILDPATH

[dependencies]
exact-windows-app = { path = HOSTPATH, features = ["modules", RUNNER] }

[profile.dev]
debug = 0
panic = "unwind"
incremental = false

[profile.dev.package."*"]
opt-level = 2

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "unwind"
strip = true
"#;

/// Read the app's providers without compiling them, and name them in its package.
pub(super) fn collect(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
) -> Result<Option<Stage>, String> {
    stage(root, plan, app, false)
}

pub(super) fn stage(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
    testing: bool,
) -> Result<Option<Stage>, String> {
    let uniform = uniform(root)?;
    let queries = queries(root, plan, app)?;
    // A page can link a module's view and call none of its functions.
    let modules = !plan.modules.is_empty() || !plan.views.is_empty();
    if uniform {
        drawn(plan)?;
    } else if !testing && !modules && plan.surfaces.is_empty() && queries.is_none() {
        return Ok(None);
    }
    let mut stage = Stage::default();
    if modules {
        for id in local::provider_ids(plan) {
            if local::provider_interface(id) == local::app_icon::PACKAGE_ID {
                let schema = local::app_icon::desktop_provider(plan, id)?;
                schema.validate().map_err(|errors| errors[0].to_string())?;
                stage.app_icon(&schema, "exact_windows_app::modules")?;
            } else if local::provider_interface(id) == local::login_item::PACKAGE_ID {
                let mut schema = local::login_item::provider(plan, id)?;
                // A press in a tray menu belongs to the person even with the main window hidden.
                for op in &mut schema.operations {
                    op.affinity = exact_module_schema::ExecutionAffinity::Pool;
                    op.requires_foreground = false;
                }
                schema.validate().map_err(|errors| errors[0].to_string())?;
                let mut bindings = schema.clone();
                bindings.streams = local::login_item::schema().streams;
                let api = codegen::generate_windows(&bindings)?;
                let source =
                    include_bytes!("../../../../modules/packages/login-item/src/windows.rs");
                for (file, bytes) in [
                    (
                        "mod.rs",
                        format!("{PACKAGE}const APP_ID: &str = {:?};\n", app.id).into_bytes(),
                    ),
                    ("api.rs", api.into_bytes()),
                    ("implementation.rs", source.to_vec()),
                    (
                        "schema.json",
                        serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
                    ),
                ] {
                    stage.files.insert(format!("src/login_item/{file}"), bytes);
                }
                stage.packages.push("login_item".into());
            } else if local::provider_interface(id) == local::clipboard::PACKAGE_ID {
                let schema = local::clipboard_provider(
                    plan,
                    id,
                    exact_pkg_clipboard::schema(),
                    Target::Windows,
                )?;
                schema.validate().map_err(|errors| errors[0].to_string())?;
                stage.clipboard_read_image = schema.slice(local::clipboard::PASTE).is_some();
                stage.clipboard_write_image = schema.slice(local::clipboard::IMAGE).is_some();
                stage.files.insert(
                    IMAGE.into(),
                    serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
                );
            }
        }
        let release = local::inspect(root, plan, Target::Windows)?;
        for (id, digest) in &release.implementations {
            let schema = local::load(root, id, Target::Windows)?;
            let host = "exact_windows_app::modules";
            if stage.load(&schema, Target::Windows, digest, host)? {
                continue;
            }
            let mut api = codegen::generate_windows(&schema)?;
            if schema.slices.iter().flat_map(|slice| &slice.grants).any(|grant| {
                matches!(grant, exact_module_schema::GrantSpec::Capability { name } if name == "clipboard.write")
            }) {
                stage.clipboard_rgba = true;
                api.push_str(&format!("pub use {host}::write_rgba;\n"));
            }
            if schema.package_id == "local/screenshots"
                && schema
                    .operations
                    .iter()
                    .any(|op| op.name == "saveScreenshot")
            {
                if !app.grants.iter().any(|g| g == "fs.write screenshots:/") {
                    return Err(
                        "Add `fs.write screenshots:/` to app.json grants to use saveScreenshot."
                            .into(),
                    );
                }
                let reads = app.preview_reads().collect::<Vec<_>>().join("\n");
                if reads.is_empty() {
                    return Err("Grant saveScreenshot its source in app.json, such as `fs.read app:/data/shot.png`.".into());
                }
                // The program identity covers these grants as well as the module's source.
                api.push_str(&format!(
                    "pub use {host}::copy_screenshot;\npub const READS: &str = {reads:?};\n"
                ));
            }
            stage.add(root, &schema, Target::Windows, (PACKAGE, api))?;
        }
    }
    let mut identity = app.id.clone();
    if let Some(selected) = queries {
        let names = exact_core_plan::app_sources(plan);
        // An edit to the data crate replaces the program even when the plan stays the same.
        let hash = if selected.supply == exact_engine_carrier::Supply::Sdk {
            let mut hash = Sha256::new();
            for path in exact_engine_carrier::contents(&selected.data) {
                if path.is_file() {
                    let name = path.strip_prefix(&selected.data).unwrap();
                    hash.update(Sha256::digest(name.as_os_str().as_encoded_bytes()));
                    hash.update(digest(&path)?);
                }
            }
            hash.finalize().into()
        } else {
            crate::ops::providers::data_inputs(&selected)?.sources()?
        };
        identity.push_str(&format!(
            " {:?} {:?} {names:?} {}",
            selected.package,
            selected.constructor,
            exact_delivery::encode_hex(hash)
        ));
        stage.queries = Some((selected, names));
    }
    let digest = match uniform {
        true => stage.identity(&format!("{identity} uniform")),
        false => stage.identity(&identity),
    };
    let mut stamp = exact_delivery::encode_hex(digest);
    if stage.queries.is_some() {
        stamp.insert_str(0, "queries:");
    }
    app.providers = Some(stamp);
    Ok(Some(stage))
}

fn queries(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
) -> Result<Option<exact_engine_carrier::live::Selection>, String> {
    use exact_engine_carrier::live;
    if !exact_core_plan::has_app_sources(plan) || !live::unanswered(root) {
        return Ok(None);
    }
    let manifest = contract::Manifest::read(root)?;
    let Some(package) = manifest
        .json
        .pointer("/rust/module/package")
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    // Admission still checks the rest of the plan if this provider fails.
    // The author chose Rust, so a missing app.ts export is no further error.
    app.providers = Some("queries:".into());
    let names = exact_core_plan::app_sources(plan).join(", ");
    if !manifest.data_actor().is_empty() {
        return Err(format!(
            "Remove dataActor for rust.module.package `{package}` or export {names} from app.ts."
        ));
    }
    let grants = contract::data_grants(root)?;
    let mut selected = live::resource_queries(root, package, plan, false)
        .map_err(|why| format!("Windows cannot answer {names}. {why}"))?;
    selected.grants = grants;
    Ok(Some(selected))
}

/// Refuses what the uniform renderer does not draw on Windows yet (LLP 1172.023.007 D19).
fn drawn(plan: &Plan) -> Result<(), String> {
    let what = if !plan.surfaces.is_empty() {
        "a canvas"
    } else if plan
        .nodes
        .iter()
        .any(|n| exact_core_plan::presentation::transforms_box(plan, &n))
    {
        "a box with `scale`, `rotate`, `translate` or `transform`"
    } else {
        return Ok(());
    };
    Err(format!(
        "The uniform renderer does not draw {what} on Windows yet. Remove it, or remove `renderer` from app.json."
    ))
}

/// Cargo, once everything that compiles a program of this kind is here.
pub(super) fn cargo(runner: api::Runner) -> Result<PathBuf, String> {
    let cargo = crate::ops::release::windows::cargo_path();
    let clang_env = msvc(std::env::consts::ARCH).clang;
    let set_clang = format!("LLVM's clang-cl for app.ts, with {clang_env}=clang-cl set");
    let mut missing: Vec<&str> = Vec::new();
    if cargo.is_none() {
        missing.push("Rust from https://rustup.rs");
    }
    if !linker() {
        missing.push(CPP);
    }
    let clang = || {
        let compiler = std::env::var_os(clang_env)?;
        let asked = Command::new(compiler).arg("--version").output().ok()?;
        asked.status.success().then_some(())
    };
    if runner >= api::Runner::Script && clang().is_none() {
        missing.push(&set_clang);
    }
    let cargo = cargo
        .filter(|_| missing.is_empty())
        .ok_or_else(|| missing_tools(&missing))?;
    source()?;
    Ok(cargo)
}

fn missing_tools(missing: &[&str]) -> String {
    format!(
            "Windows tests and apps with native modules, Rust queries, surfaces or the uniform renderer compile on this computer. Install {}, then open a new terminal.",
            missing.join(" and ")
        )
}

/// Whether Visual Studio or its build tools have the C++ compiler and linker.
pub(in crate::ops) fn linker() -> bool {
    // A developer prompt or a toolchain without an installer sets these.
    let set = |name| std::env::var_os(name).is_some();
    if !cfg!(windows) || set("VCINSTALLDIR") || set("LIB") {
        return true;
    }
    // Visual Studio's installer keeps this program at one address.
    let Some(programs) = std::env::var_os("ProgramFiles(x86)") else {
        return false;
    };
    let query = Path::new(&programs).join("Microsoft Visual Studio/Installer/vswhere.exe");
    let found = Command::new(query)
        .args(["-products", "*", "-property", "installationPath"])
        .args(["-requires", msvc(std::env::consts::ARCH).component])
        .output();
    found.is_ok_and(|found| found.status.success() && !found.stdout.is_empty())
}

/// The host's source: `windows-sdk` beside `exact`, or the checkout that built `exact`.
fn source() -> Result<PathBuf, String> {
    let installed = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("windows-sdk");
    let sources = [installed.clone(), contract::root::checkout()];
    let whole = |source: &PathBuf| {
        let files = ["Cargo.lock", "host/windows/app/Cargo.toml"];
        files.iter().all(|file| source.join(file).is_file())
    };
    sources
        .into_iter()
        .find(whole)
        .ok_or_else(|| missing_source(&installed))
}

fn missing_source(installed: &Path) -> String {
    format!(
        "Windows tests and apps with native modules, Rust queries, surfaces or the uniform renderer need the Windows host source. Put the Exact source of this version in {}.",
        installed.display()
    )
}

/// The key of the builds that used `source`. Cargo compares the files of a checkout itself.
fn key(source: &Path) -> Result<[u8; 32], String> {
    if source == contract::root::checkout() {
        return Ok(Sha256::digest(source.as_os_str().as_encoded_bytes()).into());
    }
    sdk_identity(source).map_err(|e| format!("{}: {e}", source.display()))
}

/// Cargo can add 160 characters below the module directory for an MSVC import
/// library or an rlib. The linker still refuses a path of 260 UTF-16 units.
fn module_builds(
    root: &Path,
    local: Option<&Path>,
) -> std::io::Result<(PathBuf, Option<std::fs::File>)> {
    let modules = root.join("target/exact-windows/modules");
    let units = |path: &Path| path.to_string_lossy().encode_utf16().count();
    let length = units(&modules);
    if length + 160 >= 260 {
        if let Some(local) = local.filter(|path| path.is_absolute()) {
            let cache = local.join("exact/windows");
            // A leased workspace adds a separator and 16 digits of the app's key.
            if units(&cache) + 17 < length {
                let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
                let (path, lease) = exact_native_cache::workspace(&cache, key.into(), 4)?;
                return Ok((path, Some(lease)));
            }
        }
    }
    Ok((modules, None))
}

fn digest(path: &Path) -> Result<[u8; 32], String> {
    let mut library = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut library, &mut hash).map_err(|e| e.to_string())?;
    Ok(hash.finalize().into())
}

/// Compile the staged providers into `output`, with their libraries beside it.
pub(super) fn link(
    root: &Path,
    (stage, plan, surfaces): (&Stage, &Plan, Option<&super::Surfaces>),
    (app, runner, testing, embedded): (&api::App, api::Runner, bool, Option<&[u8]>),
    release: bool,
    cargo: &Path,
    output: &Path,
) -> Result<super::SurfaceBuild, String> {
    let folder = output.parent().ok_or("the program needs a folder")?;
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (builds, _lease) = module_builds(root, local.as_deref())
        .map_err(|e| format!("Windows module build directory: {e}"))?;
    let mut libraries = Vec::new();
    for library in &stage.libraries {
        let cache = builds.join("rust");
        library.build(root, &cache, exact_toolchain_api::TARGET, folder)?;
        let file = library.file();
        let hash = digest(&folder.join(&file))?;
        libraries.push((file, hash));
    }
    let source = source()?;
    let lock = source.join("Cargo.lock");
    let lock = std::fs::read(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    let mut built_surface = super::SurfaceBuild::default();
    if let Some(library) = surfaces {
        let out = root.join("target/exact-windows/surface");
        let file = folder.join("surface.dll");
        let read = library.write(&source, root, &out, &file)?;
        let digest = digest(&file)?;
        built_surface = super::SurfaceBuild {
            read,
            digest: Some(digest),
        };
    }
    let uniform = uniform(root)?;
    let (mut stage, manifest) = program(
        (stage, uniform, embedded.is_some()),
        &source,
        runner,
        app.providers.as_deref().unwrap_or_default(),
        &libraries,
        built_surface
            .digest
            .map(|digest| (digest, exact_core_plan::uses_canvas_capture(plan))),
    )?;
    if let Some(bytes) = embedded {
        stage.files.insert("src/app.exact".into(), bytes.to_vec());
        for name in libraries
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(surfaces.map(|_| "surface.dll"))
        {
            let bytes = std::fs::read(folder.join(name)).map_err(|e| format!("{name}: {e}"))?;
            stage.files.insert(format!("src/{name}"), bytes);
        }
    }
    let sdk = Sdk {
        host: "Windows",
        root: &source,
        lock: &lock,
        manifest: &manifest,
        builds: &builds.join("v1"),
        key: key(&source)?,
    };
    sdk.build(
        &stage,
        cargo,
        release,
        (PROGRAM, output),
        |cargo, target, vendor| {
            if testing {
                cargo.args(["--features", "exact-windows-app/authored-tests"]);
            }
            configure(cargo, release, uniform, &source, target, vendor)
        },
    )?;
    if stage.queries.is_some() || !stage.libraries.is_empty() {
        verify_providers(root, plan, app)?;
    }
    Ok(built_surface)
}

fn verify_providers(root: &Path, plan: &Plan, app: &api::App) -> Result<(), String> {
    let mut now = app.clone();
    now.providers = None;
    collect(root, plan, &mut now)?;
    if now.providers != app.providers {
        return Err("A Rust provider changed during the build. Build again.".into());
    }
    Ok(())
}

fn configure(
    cargo: &mut Command,
    release: bool,
    uniform: bool,
    source: &Path,
    target: &Path,
    vendor: Option<&Path>,
) -> Result<(), String> {
    // Every crate, including those that compile C or C++, needs the same static runtime.
    let mut flags = vec!["-Ctarget-feature=+crt-static".to_owned()];
    if uniform {
        flags.extend(UNIFORM_FLAGS.split_whitespace().map(str::to_owned));
    }
    if release {
        use local::rust::build::{remap_paths, variables};
        let cwd = cargo.get_current_dir().expect("SDK workspace");
        let mut roots = vec![
            (target.to_owned(), "target"),
            (sysroot(cwd)?, "rust"),
            (source.to_owned(), "exact"),
        ];
        if let Some(vendor) = vendor {
            roots.push((vendor.to_owned(), "cargo"));
        }
        let env = variables(std::env::vars_os(), cfg!(windows));
        flags.push(remap_paths(cwd, &env, roots));
    }
    cargo.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
    Ok(())
}

/// Ask in the staged workspace, where the SDK pins Cargo's toolchain.
fn sysroot(cwd: &Path) -> Result<PathBuf, String> {
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rust = Command::new(compiler)
        .current_dir(cwd)
        .env_remove("RUSTUP_TOOLCHAIN")
        .args(["--print", "sysroot"])
        .output()
        .map_err(|e| format!("Cannot run rustc --print sysroot: {e}"))?;
    let root = std::str::from_utf8(&rust.stdout)
        .unwrap_or_default()
        .trim_end();
    if !rust.status.success() || !Path::new(root).is_absolute() {
        return Err(format!(
            "Cannot locate the Rust toolchain. Run rustc --print sysroot. {}",
            String::from_utf8_lossy(&rust.stderr)
        ));
    }
    Ok(root.into())
}

fn program(
    (stage, uniform, portable): (&Stage, bool, bool),
    source: &Path,
    runner: api::Runner,
    identity: &str,
    libraries: &[(String, [u8; 32])],
    surface: Option<([u8; 32], bool)>,
) -> Result<(Stage, String), String> {
    let (feature, variant) = match runner {
        api::Runner::Plain => ("standard", "Plain"),
        api::Runner::Script => ("script", "Script"),
        api::Runner::Web => ("web", "Web"),
        api::Runner::Streams => ("streams", "Streams"),
        api::Runner::Sockets => ("sockets", "Sockets"),
        api::Runner::Standard => ("standard", "Standard"),
        api::Runner::PictureCache => ("picture-cache", "PictureCache"),
    };
    let mut extra_args = String::new();
    let mut feature = format!("{feature:?}");
    let mut lookup = String::new();
    if portable {
        feature.push_str(r#", "portable""#);
        extra_args.push_str(r#", include_bytes!("app.exact")"#);
    }
    if !libraries.is_empty() {
        lookup.push_str("fn library(name: &str) -> Result<std::path::PathBuf, String> {\n");
        if portable {
            lookup.push_str("match name {\n");
            for (name, digest) in libraries {
                lookup.push_str(&format!(
                    "{name:?} => exact_windows_app::modules::library(name, {digest:?}, include_bytes!({name:?})),\n"
                ));
            }
            lookup.push_str("_ => Err(name.into()), }\n");
        } else {
            lookup.push_str("Ok(name.into())\n");
        }
        lookup.push_str("}\n");
    }
    if let Some((digest, capture)) = surface {
        extra_args.push_str(&format!(", {digest:?}"));
        if portable {
            extra_args.push_str(r#", include_bytes!("surface.dll")"#);
        }
        feature.push_str(r#", "surfaces""#);
        if capture {
            feature.push_str(r#", "canvas-capture""#);
        }
    }
    if uniform {
        feature.push_str(r#", "uniform""#);
    }
    if stage.files.contains_key("src/login_item/mod.rs") {
        feature.push_str(r#", "login-item""#);
    }
    if stage.clipboard_rgba {
        feature.push_str(r#", "clipboard-rgba""#);
    }
    if stage.files.contains_key(IMAGE) {
        if stage.clipboard_read_image {
            feature.push_str(r#", "clipboard-read-image""#);
        }
        if stage.clipboard_write_image {
            feature.push_str(r#", "clipboard-image""#);
        }
        extra_args.push_str(r#", include_bytes!("clipboard.json")"#);
    }
    let mut dependencies = String::new();
    if let Some((query, names)) = &stage.queries {
        if query.sdk.canonicalize().ok() != source.canonicalize().ok() {
            return Err("Build with the Windows CLI from the same checkout as exact-data-seam and exact-logic-abi.".into());
        }
        feature.push_str(r#", "queries""#);
        let make = exact_engine_carrier::construct(&query.constructor);
        let grants = &query.grants;
        let mut host = "exact_engine_carrier::Nothing".to_owned();
        if query.keeps_secrets() {
            feature.push_str(r#", "query-secrets""#);
            host = format!("exact_windows_app::modules::query_secrets(app, {grants:?})");
        }
        if query.keeps_files() {
            feature.push_str(r#", "query-files""#);
            host = format!("exact_windows_app::modules::query_files(app, {grants:?}, {host})");
        }
        extra_args.push_str(&format!(
            ", &{names:?}, |app| exact_windows_app::modules::Queries::linked_with(|| {make}, {host})"
        ));
        dependencies = format!(
            "app-data = {}\nexact-engine-carrier = {{ path = {} }}\n",
            crate::ops::providers::app_data(query)?,
            quoted(&source.join("engine/carrier"))?
        );
    }
    let manifest = MANIFEST
        .replace("RUNNER", &feature)
        .replace(
            "BUILDPATH",
            &quoted(&source.join("host/windows/manifest.rs"))?,
        )
        .replace("HOSTPATH", &quoted(&source.join("host/windows/app"))?)
        .replace("[dependencies]", &format!("[dependencies]\n{dependencies}"));
    let manifest = match &stage.queries {
        Some((query, _)) => manifest + &exact_engine_carrier::app_patches(&query.data, source)?,
        None => manifest,
    };
    let (mut modules, mut packages) = (String::new(), String::new());
    stage.link_icon(&mut modules, &mut packages);
    for name in &stage.packages {
        modules.push_str(&format!("mod {name};\n"));
        packages.push_str(&format!("{name}::package()?, "));
    }
    let main = format!(
        "#![cfg_attr(windows, windows_subsystem = \"windows\")]
{modules}
{lookup}
fn main() {{
    use exact_windows_app::modules::{{main, Runner}};
    main(Runner::{variant}, {identity:?}, || Ok(vec![{packages}]), &{libraries:?}{extra_args});
}}
"
    );
    let mut stage = stage.clone();
    stage.files.insert("src/main.rs".into(), main.into_bytes());
    Ok((stage, manifest))
}

#[cfg(test)]
mod tests;
