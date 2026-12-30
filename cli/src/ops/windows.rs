//! Windows builds stamp a prebuilt program with the app's package (LLP 1271.001).
use super::{dev::watch::InputWatch, providers::Stage, stage};
use exact_diag::{ids, Diagnostic};
use exact_js_ts_build::calls;
use exact_module_schema::local::rust::desktop;
use exact_op::{Outcome, Request};
use exact_plan::Plan;
use exact_toolchain_api::{plan_host_target, HostEnvironment, ReleasePlatform, Target, TARGET};
use exact_windows_api as api;
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

pub(super) mod providers;
#[cfg(any(windows, test))]
mod receipt;
mod resources;
#[cfg(windows)]
pub(super) mod tests_host;
use stage::Surfaces;

#[derive(Default)]
struct SurfaceBuild {
    read: BTreeSet<PathBuf>,
    digest: Option<[u8; 32]>,
}

fn surfaces(map: &contract::SourceMap, plan: &Plan) -> Result<Option<Surfaces>, String> {
    if plan.surfaces.is_empty() {
        return Ok(None);
    }
    let surfaces = Surfaces::new(map, plan)?;
    if exact_core_plan::uses_canvas_capture(plan) {
        let mut config = contract::Manifest::read(map.compiled_app_root())?;
        if let Some(grants) = config.json["grants"].as_array_mut() {
            grants.retain(|value| value.as_str().is_some_and(api::App::capture_write));
        }
        exact_apple_tool::build::capture_folders(plan, &config.json, &surfaces.rows)?;
    }
    Ok(Some(surfaces))
}

const PACKAGE: &str = "app.exact";
const UNSIGNED: &str = "Windows can warn about it because it is unsigned.";

fn platform() -> Result<(), String> {
    let host = Target::parse(TARGET).map_err(|e| e.reason)?;
    plan_host_target(host, ReleasePlatform::Windows, HostEnvironment::default())
        .map_err(|e| e.reason)?;
    Ok(())
}

/// Find the installed program for `runner`. A release refuses a debug build of it.
fn probe(runner: api::Runner, release: bool) -> Result<PathBuf, String> {
    let program = runner.program();
    let (path, answer) = stage::installed(&format!("{program}{}", std::env::consts::EXE_SUFFIX));
    verify_runner(runner, release, path, answer)
}

fn verify_runner(
    runner: api::Runner,
    release: bool,
    path: PathBuf,
    answer: Option<String>,
) -> Result<PathBuf, String> {
    let program = runner.program();
    let protocol = api::protocol(runner);
    let fix = || {
        let features = match runner {
            api::Runner::Plain => "",
            api::Runner::Standard => " --features standard",
            api::Runner::PictureCache => " --features picture-cache",
            api::Runner::Script => " --features script",
            api::Runner::Web => " --features web",
            api::Runner::Streams => " --features streams",
            api::Runner::Sockets => " --features sockets",
        };
        format!("In the Exact source, run `cargo build --release -p exact-windows-app --bin {program}{features}` and copy the program to {}.", path.display())
    };
    match answer
        .as_deref()
        .map(|a| a.strip_suffix(" debug").unwrap_or(a))
    {
        None => Err(format!(
            "{program} is not installed beside exact. {}",
            fix()
        )),
        Some(found) if found != protocol => {
            Err(format!("{program} is from another version. {}", fix()))
        }
        _ if release && answer.as_ref().is_some_and(|a| a.ends_with(" debug")) => {
            Err(format!("{program} is a debug build. {}", fix()))
        }
        _ => Ok(path),
    }
}

/// Every general program is installed. The answer is what an app with native modules needs
/// in addition.
pub(super) fn setup() -> Result<Option<String>, String> {
    general(|runner| probe(runner, false))?;
    Ok(providers::cargo(api::Runner::Standard).err())
}

fn general(probe: impl Fn(api::Runner) -> Result<PathBuf, String>) -> Result<(), String> {
    api::Runner::GENERAL
        .into_iter()
        .try_for_each(|runner| probe(runner).map(drop))
}

/// The streams that the app declares, as its package holds them.
fn streams(root: &Path, plan: &Plan, dev: bool) -> Result<String, String> {
    contract::Manifest::read(root)?.native_streams(plan, true, dev)
}

pub(super) fn select_scroll_views(root: &Path, map: &contract::SourceMap, plan: &mut Plan) {
    let app = api::describe(root, false).unwrap_or_default();
    map.select_scroll_views(plan, |plan| api::scrolling(plan, &app));
}

/// The bytecode of app.ts.
fn functions(map: &contract::SourceMap, plan: &Plan, release: bool) -> Result<Vec<u8>, String> {
    let compile = |dir: &Path,
                   declarations: &str,
                   sources: &[String],
                   release,
                   env: &exact_js_ts_build::PublicEnv| {
        calls::compile_windows(dir, declarations, sources, release, env, api::sends)
    };
    super::linux::compile_script(compile, map, plan, &[], release)
}

/// What the runner would decline, in the order of the plan.
pub(super) fn check(
    root: &Path,
    map: &contract::SourceMap,
    plan: &Plan,
    pack: bool,
) -> Vec<api::Refusal> {
    let described = api::describe(root, false);
    let unnamed = described.as_ref().err().cloned();
    let mut app = described.unwrap_or_default();
    let streams = streams(root, plan, false).map(|rows| app.streams = rows);
    let modules = providers::collect(root, plan, &mut app);
    let provider_error = match modules {
        Ok(Some(stage)) if pack && stage.queries.is_some() => {
            let names = exact_core_plan::app_sources(plan).join(", ");
            Some(format!("A prebuilt Windows runner cannot link rust.module.package for {names}. Omit --host-pack to build a standalone program."))
        }
        Err(reason) => Some(reason),
        _ => None,
    };
    let mut refusals = match api::admit(plan, &app) {
        Ok(_) => {
            let script = app.script && exact_core_plan::has_app_sources(plan);
            let script =
                script.then(|| functions(map, plan, false).map(|bytes| app.module = bytes));
            let errors = script
                .and_then(Result::err)
                .into_iter()
                .chain(app.check_id(plan).err())
                .chain(surfaces(map, plan).err());
            errors.map(api::Refusal::from).collect()
        }
        Err(refusals) => refusals,
    };
    refusals.extend(provider_error.map(api::Refusal::from));
    if let Some((manifest, _)) = map.admitted_manifest() {
        let errors = resources::read(root, manifest).err();
        refusals.extend(errors.into_iter().flatten().map(api::Refusal::from));
    }
    refusals.extend(api::Art::collect(root, plan).err().unwrap_or_default());
    refusals.extend(unnamed.or(streams.err()).map(api::Refusal::from));
    refusals
}

pub(super) struct Package {
    testing: bool,
    pub(super) app: api::App,
    pub(super) runner: api::Runner,
    /// It has a folder, which one process holds at a time.
    keeps: bool,
    bytes: Vec<u8>,
    /// Native modules, which need a program of their own, and the page that uses them.
    modules: Option<(Stage, Plan)>,
    surfaces: Option<Surfaces>,
    /// Empty for `exact dev`, which leaves the program as it is.
    #[cfg_attr(not(windows), expect(dead_code))]
    resources: resources::Resources,
}

impl Package {
    /// What builds the program: Cargo for native modules, or else the program itself.
    fn tool(&self, release: bool) -> Result<PathBuf, String> {
        match self.modules {
            Some(_) => providers::cargo(self.runner),
            None => probe(self.runner, release),
        }
    }

    /// The program that `tool` gives this package. A compiled one is in `dir`.
    fn host(
        &self,
        root: &Path,
        tool: PathBuf,
        release: bool,
        dir: &Path,
        portable: bool,
    ) -> Result<(PathBuf, SurfaceBuild), String> {
        let Some((stage, plan)) = &self.modules else {
            return Ok((tool, SurfaceBuild::default()));
        };
        let output = dir.join(self.program());
        let surface = providers::link(
            root,
            (stage, plan, self.surfaces.as_ref()),
            (
                &self.app,
                self.runner,
                self.testing,
                portable.then_some(&self.bytes),
            ),
            release,
            &tool,
            &output,
        )?;
        Ok((output, surface))
    }

    fn program(&self) -> String {
        format!("{}{}", self.app.file_name(), std::env::consts::EXE_SUFFIX)
    }
}

pub(super) fn compile(root: &Path, dev: bool) -> Result<Package, String> {
    compile_for(root, dev, false)
}

fn compile_for(root: &Path, dev: bool, testing: bool) -> Result<Package, String> {
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&root.join("app.contract"), "windows")
        .map_err(|errors| contract::format_compile_errors(&errors))?;
    let contract::PortCompiled::Ordinary(mut plan, map) = compiled else {
        return Err(COLLECTION.into());
    };
    select_scroll_views(root, &map, &mut plan);
    let listed = |refusals: Vec<api::Refusal>| {
        let all: Vec<_> = refusals.into_iter().map(|r| r.message).collect();
        all.join("\n")
    };
    let mut app = api::describe(root, dev)?;
    if testing && !root.join("app.json").exists() {
        app.id = "local.exact.test".into();
    }
    app.streams = streams(root, &plan, dev)?;
    let resources = match map.admitted_manifest().filter(|_| !dev) {
        Some((manifest, _)) => resources::read(root, manifest).map_err(|all| all.join("\n"))?,
        None => Default::default(),
    };
    // The check also reads what a literal argument left out of the plan.
    if let Some((full, map)) = map.unpruned() {
        let mut full = full.clone();
        select_scroll_views(root, map, &mut full);
        let mut full_app = app.clone();
        providers::collect(root, &full, &mut full_app)?;
        api::admit(&full, &full_app).map_err(listed)?;
        surfaces(map, &full)?;
        api::Art::collect(root, &full).map_err(listed)?;
    }
    let modules = providers::stage(root, &plan, &mut app, testing)?;
    let runner = api::admit(&plan, &app).map_err(listed)?;
    if app.script && exact_core_plan::has_app_sources(&plan) {
        app.module = functions(&map, &plan, !dev)?;
    }
    app.surfaces
        .retain(|name| plan.surfaces.iter().any(|s| plan.str(s.name) == name));
    let art = api::Art::collect(root, &plan).map_err(listed)?;
    let bytes = api::encode(&app, &plan, &art)?;
    let keeps = api::keeps(&app, &plan);
    Ok(Package {
        testing,
        app,
        runner,
        keeps,
        bytes,
        surfaces: surfaces(&map, &plan)?,
        modules: modules.map(|stage| (stage, plan)),
        resources,
    })
}

pub(super) const COLLECTION: &str = "Windows cannot open an app with a data collection yet.";

/// Write the package into `dir` and have the installed program read it. A new
/// copy of the program could wait half a minute for a virus scan.
fn pack(package: &Package, host: &Path, dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(PACKAGE);
    fs::write(&path, &package.bytes).map_err(|e| format!("{}: {e}", dir.display()))?;
    verify(host, Some(&path))?;
    Ok(path)
}

fn verify(host: &Path, package: Option<&Path>) -> Result<(), String> {
    let output = Command::new(host)
        .arg("--verify")
        .args(package)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "the program refused this app. {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// Write the package, and beside it the program under the app's name.
fn stamp(package: &Package, host: &Path, dir: &Path) -> Result<PathBuf, String> {
    pack(package, host, dir)?;
    let program = dir.join(package.program());
    if program != host {
        fs::copy(host, &program).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(program)
}

/// The longest that Windows can read a new program after its first run.
const SCAN: Duration = Duration::from_secs(60);

fn scan_wait() -> impl FnMut() -> bool {
    let end = Instant::now() + SCAN;
    move || {
        std::thread::sleep(Duration::from_millis(50));
        Instant::now() < end
    }
}

// A scanner can hold the program after verification. Windows reports either access
// denied or a sharing violation (32) until the scanner closes its handle.
fn scanning(error: &io::Error) -> bool {
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(32))
}

/// Move `from`, which the build alone uses. Windows' own services and virus scanners read a
/// program after its first run. No move succeeds meanwhile, so try again while `wait` allows.
fn settle(from: &Path, to: &Path, mut wait: impl FnMut() -> bool) -> io::Result<()> {
    loop {
        match fs::rename(from, to) {
            Err(e) if scanning(&e) && wait() => (),
            done => return done,
        }
    }
}

fn unused(path: &Path) -> String {
    format!("{} is in use. Choose an unused .exe path.", path.display())
}

fn publish_exe(host: PathBuf, output: &Path, mut wait: impl FnMut() -> bool) -> Result<(), String> {
    let mut program = tempfile::TempPath::try_from_path(host).map_err(|e| e.to_string())?;
    loop {
        match program.persist_noclobber(output) {
            Ok(()) => return Ok(()),
            Err(e)
                if e.error.kind() == io::ErrorKind::AlreadyExists
                    || output.symlink_metadata().is_ok() =>
            {
                return Err(unused(output))
            }
            Err(e) if scanning(&e.error) && wait() => program = e.path,
            Err(e) => return Err(format!("Cannot publish {}: {e}", output.display())),
        }
    }
}

/// Move a finished build and its archive into place, unless the previous build is
/// running. Windows lets a running program's folder move, so ask to write to the
/// program first. A failure leaves the previous build and archive.
fn publish(
    built: &Path,
    dest: &Path,
    program: &str,
    archive: Option<(&Path, &Path)>,
) -> Result<(), String> {
    let foreign = |path: &Path| {
        format!(
            "{} is not part of the app's build. Move it or choose another --out.",
            path.display()
        )
    };
    if let Some((_, at)) = archive.filter(|(_, at)| at.exists()) {
        let bytes = fs::read(at).map_err(|e| format!("{}: {e}", at.display()))?;
        let folder = dest.file_name().unwrap_or_default().to_string_lossy();
        if !is_archive(&bytes, &folder) {
            return Err(foreign(at));
        }
    }
    let mut old = None;
    if dest.exists() {
        let ours = |entry: &fs::DirEntry| {
            let name = entry.file_name();
            let file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let known = name == PACKAGE || name == program;
            file && (known || is_library(name.as_encoded_bytes()))
        };
        let entries: Result<Vec<_>, _> = fs::read_dir(dest).and_then(|all| all.collect());
        let entries = entries.map_err(|e| format!("{}: {e}", dest.display()))?;
        let package = || fs::read(dest.join(PACKAGE)).is_ok_and(|bytes| api::is_package(&bytes));
        let other = entries.iter().find(|e| !ours(e));
        // A program or a package without the other beside it is somebody else's.
        let whole = package() && entries.iter().any(|e| e.file_name() == program);
        let other = other.or(entries.first().filter(|_| !whole));
        if let Some(other) = other {
            return Err(foreign(&other.path()));
        }
        let busy = |e: io::Error| {
            format!(
                "{} is in use. Close {program} and build again. ({e})",
                dest.display()
            )
        };
        let running = dest.join(program);
        if running.exists() {
            fs::File::options()
                .write(true)
                .open(running)
                .map_err(busy)?;
        }
        let aside = tempfile::Builder::new()
            .prefix(".old-")
            .tempdir_in(dest.parent().unwrap())
            .map_err(|e| e.to_string())?;
        fs::rename(dest, aside.path().join("app")).map_err(busy)?;
        old = Some(aside);
    }
    let mut wait = scan_wait();
    let moved = settle(built, dest, &mut wait).map_err(|e| (e, dest));
    let moved = moved.and_then(|()| {
        let Some((made, at)) = archive else {
            return Ok(());
        };
        settle(made, at, &mut wait).map_err(|e| {
            let _ = fs::rename(dest, built);
            (e, at)
        })
    });
    moved.map_err(|(e, at)| {
        let kept = old.and_then(|old| restore(old, dest));
        let kept = kept.map(|at| format!(" The previous build is in {}.", at.display()));
        format!("{}: {e}.{}", at.display(), kept.unwrap_or_default())
    })
}

/// Whether `file` is the library of a module, which lies beside the program.
fn is_library(file: &[u8]) -> bool {
    if file == b"surface.dll" {
        return true;
    }
    let name = file.strip_prefix(desktop::PREFIX.as_bytes());
    let name = name.and_then(|name| name.strip_suffix(b".dll"));
    let word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    name.is_some_and(|name| !name.is_empty() && name.iter().all(word))
}

/// Whether `bytes` is a zip file of one build: `folder` with the package, the program that has
/// the folder's name and the libraries of its modules.
fn is_archive(bytes: &[u8], folder: &str) -> bool {
    let number = |at: usize, size: usize| {
        let field = bytes.get(at..at + size)?;
        Some(field.iter().rev().fold(0, |n, &b| n << 8 | usize::from(b)))
    };
    // The file ends with a 22-byte record of where its list of entries starts.
    let list = || {
        let end = bytes.len().checked_sub(22)?;
        bytes[end..].strip_prefix(b"PK\x05\x06")?;
        let mut at = number(end + 16, 4)?;
        let mut entries = Vec::new();
        for _ in 0..number(end + 10, 2)? {
            let name = at + 46;
            let next = name + number(at + 28, 2)?;
            let path = &bytes.get(at..next)?.strip_prefix(b"PK\x01\x02")?[42..];
            let slash = path.iter().position(|&b| b == b'/')?;
            entries.push((&path[..slash], &path[slash + 1..]));
            at = next + number(at + 30, 2)? + number(at + 32, 2)?;
        }
        Some(entries)
    };
    let mut files = list().unwrap_or_default();
    let one = files.windows(2).all(|pair| pair[0].0 == pair[1].0);
    files.retain(|(_, file)| !file.is_empty() && !is_library(file));
    files.sort_by_key(|(_, file)| *file != PACKAGE.as_bytes());
    matches!(files[..], [(home, package), (_, program)]
        if one && named(home, folder) && package == PACKAGE.as_bytes()
            && program.strip_suffix(b".exe") == Some(home))
}

/// Whether the archiver can have written `name` as `found`. In the system's code page a letter
/// outside ASCII takes one byte or more, or becomes a similar ASCII letter.
fn named(found: &[u8], name: &str) -> bool {
    let mut ends = BTreeSet::from([0]);
    for c in name.chars() {
        let after = ends.iter().flat_map(|&at| {
            let most = match found.get(at) {
                Some(&byte) if c.is_ascii() => usize::from(byte == c as u8),
                Some(0x80..) => c.len_utf8(),
                other => usize::from(other.is_some()),
            };
            (1..=most).map(move |size| at + size)
        });
        ends = after.collect();
    }
    ends.contains(&found.len())
}

/// Put the previous build back. The result is where it stays when that fails.
fn restore(old: tempfile::TempDir, dest: &Path) -> Option<PathBuf> {
    let kept = old.path().join("app");
    fs::rename(kept, dest).err().map(|_| old.keep().join("app"))
}

/// The archive beside an app's folder.
fn archive(folder: &Path) -> PathBuf {
    let mut path = folder.as_os_str().to_owned();
    path.push(".zip");
    path.into()
}

/// Windows includes this archiver. It picks the format from the file name.
fn zip(folder: &Path) -> Result<PathBuf, String> {
    let path = archive(folder);
    let system = std::env::var_os("SystemRoot").ok_or("SystemRoot is not set")?;
    let output = Command::new(Path::new(&system).join("System32").join("tar.exe"))
        .arg("-acf")
        .arg(&path)
        .arg("-C")
        .arg(folder.parent().unwrap())
        .arg(folder.file_name().unwrap())
        .output()
        .map_err(|e| format!("tar.exe: {e}"))?;
    if output.status.success() {
        return Ok(path);
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

pub(super) fn build(request: &Request) -> Outcome {
    build_inner(request).unwrap_or_else(|error| {
        Outcome::refused(vec![crate::module_error(
            &request.cwd,
            &error,
            &request.argv,
        )
        .unwrap_or_else(|| {
            Diagnostic::new(ids::CHECK_FINDING, format!("Windows build: {error}"))
                .lost("No package was produced.")
        })])
    })
}

fn build_inner(request: &Request) -> Result<Outcome, String> {
    let release = request.flag("release");
    let output = request.cwd.join(
        request
            .string("out")
            .unwrap_or("target/exact-windows/build"),
    );
    let portable = output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if output
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(".exe"))
    {
        return Err("Choose a name before .exe.".into());
    }
    if portable {
        if let Some(parent) = output.ancestors().skip(1).find(|p| p.exists()) {
            if !parent.is_dir() {
                return Err(format!(
                    "{} is not a directory. Choose a folder for the executable.",
                    parent.display()
                ));
            }
        }
        match output.symlink_metadata() {
            Ok(_) => return Err(unused(&output)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(format!("{}: {e}", output.display())),
        }
    }
    let package = compile(&request.cwd, false)?;
    let (mode, runner) = match package.modules {
        Some(_) => ("local-cargo", providers::PROGRAM.into()),
        None => ("local-stamp", package.runner.program()),
    };
    let mut result = json!({
        "target": "windows",
        "release": release,
        "profile": "direct",
        "build_mode": mode,
        "signed": false,
        "permits_native_code_ota": false,
        "privacy_manifest": null,
        "symbol_archive": null,
        "host": {"runner": runner, "protocol": api::protocol(package.runner)},
    });
    if portable && (!release || package.modules.is_none()) {
        return Err("A single .exe needs --release and an app compiled with Cargo (a surface, native module, Rust query or uniform renderer). Use a folder for --out instead.".into());
    }
    let name = package.app.file_name();
    let bundle = output.join(&name);
    let dir = if portable {
        result["product_path"] = json!(output);
        output.parent().ok_or("Choose a file for --out.")?
    } else {
        result["product_path"] = json!(bundle.join(format!("{name}.exe")));
        &output
    };
    let tool = platform().and_then(|()| package.tool(release));
    if request.flag("plan") {
        let blocker = tool.err();
        result["state"] = json!(blocker.as_ref().map_or("prepared", |_| "blocked"));
        result["blockers"] = json!(blocker.as_slice());
        let text = match blocker {
            None => "Windows plan admitted".into(),
            Some(why) => format!("The app passes the Windows check. This build is blocked. {why}"),
        };
        return Ok(Outcome::new(result, text));
    }
    let tool = tool?;
    let staged = fs::create_dir_all(dir)
        .and_then(|()| tempfile::Builder::new().prefix(".app-").tempdir_in(dir))
        .map_err(|e| format!("{}: {e}", output.display()))?;
    let built = staged.path().join(&name);
    fs::create_dir(&built).map_err(|e| e.to_string())?;
    let (host, _) = package.host(&request.cwd, tool, release, &built, portable)?;
    let program = if portable {
        host
    } else {
        stamp(&package, &host, &built)?
    };
    #[cfg(windows)]
    if release {
        let (version, icon) = package.resources;
        resources::write(&program, version.as_deref(), icon)?;
    }
    if portable {
        verify(&program, None)?;
        publish_exe(program, &output, scan_wait())?;
        return Ok(Outcome::new(
            result,
            format!("Share {}. {UNSIGNED}", output.display()),
        ));
    }
    let program = program.file_name().unwrap().to_owned();
    let made = release.then(|| zip(&built)).transpose()?;
    let archive = archive(&bundle);
    let moved = made.as_deref().map(|made| (made, archive.as_path()));
    publish(&built, &bundle, &program.to_string_lossy(), moved)?;
    let program = bundle.join(program);
    let mut text = format!("Run {}", program.display());
    if release {
        text.push_str(&format!("\nShare {}. {UNSIGNED}", archive.display()));
        result["archive"] = json!(archive);
    }
    result["bundle"] = json!(bundle);
    Ok(Outcome::new(result, text))
}

/// The installed program and the package it shows. `dir` holds the package.
struct Product {
    surface: SurfaceBuild,
    dir: tempfile::TempDir,
    host: PathBuf,
    package: PathBuf,
    keeps: bool,
}

impl Product {
    /// A program compiled for the app lies beside its package, which identifies its providers.
    fn program(&self) -> &Path {
        self.host
            .strip_prefix(self.dir.path())
            .unwrap_or(&self.host)
    }
}

impl stage::Product for Product {
    fn launch(&self, _: &Path) -> Result<Child, String> {
        let mut command = Command::new(&self.host);
        command.arg("--dev").arg(&self.package);
        stage::launch(&mut command, Duration::from_secs(15), "Windows")
    }

    /// The old process must let go of the app's folder first.
    fn overlaps(&self) -> bool {
        !self.keeps
    }

    fn read(&self) -> BTreeSet<PathBuf> {
        self.surface.read.clone()
    }

    fn same(&self, next: &Self) -> bool {
        let bytes = |product: &Self| fs::read(&product.package).ok();
        self.surface.digest == next.surface.digest
            && self.program() == next.program()
            && bytes(self).is_some_and(|own| Some(own) == bytes(next))
    }
}

pub(super) fn dev(request: &Request) -> Outcome {
    match develop(request) {
        Ok((rebuilds, path)) => Outcome::new(
            json!({"host": "windows", "url": null, "rebuilds": rebuilds, "simulator": null, "interactive": false, "product_path": path}),
            path.map_or_else(
                || format!("Windows dev completed {rebuilds} build(s)"),
                |p| format!("Run {}", p.display()),
            ),
        ),
        Err(e) => Outcome::refused(vec![crate::module_error(&request.cwd, &e, &request.argv)
            .unwrap_or_else(|| Diagnostic::new(ids::DEV_REFUSED, e))]),
    }
}

fn develop(request: &Request) -> Result<(u64, Option<PathBuf>), String> {
    if request.flag("lan") {
        return Err(
            "Windows dev has no web server. Run `exact dev --lan` to share the web preview.".into(),
        );
    }
    if request.flag("pick") || request.string("sim").is_some() || request.integer("port").is_some()
    {
        return Err("Windows dev takes no simulator, picker or port".into());
    }
    platform()?;
    let root = &request.cwd;
    let compile = || {
        let package = compile(root, true)?;
        let tool = package.tool(false)?;
        let output = root.join("target/exact-windows/dev");
        let dir = fs::create_dir_all(&output)
            .and_then(|()| tempfile::Builder::new().prefix("app-").tempdir_in(&output))
            .map_err(|e| format!("{}: {e}", output.display()))?;
        let (host, surface) = package.host(root, tool, false, dir.path(), false)?;
        Ok::<_, String>((package, host, dir, surface))
    };
    if request.flag("once") {
        let (package, host, dir, _) = compile()?;
        let program = stamp(&package, &host, dir.path())?;
        let _ = dir.keep();
        return Ok((1, Some(program)));
    }
    let build = || {
        let (built, host, dir, surface) = compile()?;
        let package = pack(&built, &host, dir.path())?;
        Ok(Product {
            surface,
            dir,
            host,
            package,
            keeps: built.keeps,
        })
    };
    let inputs = watch(root);
    let current = build()?;
    Ok((
        stage::develop(root, "Windows", inputs, current, build)?,
        None,
    ))
}

/// The files whose edits replace the window.
fn watch(root: &Path) -> InputWatch {
    let mut inputs = InputWatch::new(root);
    inputs.watch_typescript();
    if root.join("data").is_dir() {
        inputs.watch_data(|app| {
            let mut files = super::providers::query_files(app)?;
            files.extend([app.join("logic"), app.join("data")]);
            Ok(files)
        });
    }
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn portable_publish_preserves_a_late_arrival() {
        let dir = tempfile::tempdir().unwrap();
        let built = dir.path().join("built.exe");
        let dest = dir.path().join("Meter.exe");
        fs::write(&built, "new").unwrap();
        fs::write(&dest, "original").unwrap();
        assert!(publish_exe(built, &dest, || panic!())
            .unwrap_err()
            .contains("unused"));
        assert_eq!(fs::read(&dest).unwrap(), b"original");
    }

    #[cfg(windows)]
    #[test]
    fn portable_publish_waits_for_a_scanner() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let built = dir.path().join("built.exe");
        let dest = dir.path().join("Meter.exe");
        fs::write(&built, "new").unwrap();
        let mut scan = Some(
            fs::File::options()
                .read(true)
                .share_mode(1)
                .open(&built)
                .unwrap(),
        );
        publish_exe(built, &dest, || scan.take().is_some()).unwrap();
        assert_eq!(fs::read(dest).unwrap(), b"new");
    }

    #[test]
    fn portable_output_requires_release_cargo_and_an_unused_file() {
        let root = contract::root::checkout().join("apps");
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Meter.EXE");
        let plan = |app: &str, out: &Path, release: bool| {
            let mut args = vec![
                "build".into(),
                "windows".into(),
                "--plan".into(),
                "--out".into(),
                out.display().to_string(),
            ];
            if release {
                args.push("--release".into());
            }
            let (_, request) =
                crate::parse::parse(&crate::grammar(), &args, &root.join(app)).unwrap();
            build_inner(&request).map(|outcome| outcome.result)
        };
        let meter = |out: &Path| plan("surface-meter", out, true);
        assert!(plan("surface-meter", &exe, false)
            .unwrap_err()
            .contains("--release"));
        assert!(plan("hello", &exe, true).unwrap_err().contains("Cargo"));
        assert_eq!(meter(&exe).unwrap()["product_path"], json!(exe));
        assert_eq!(
            meter(dir.path()).unwrap()["product_path"],
            json!(dir.path().join("Meter/Meter.exe"))
        );
        fs::write(&exe, b"original").unwrap();
        assert!(meter(&exe).unwrap_err().contains("unused"));
        assert!(meter(&exe.join("nested.exe")).is_err());
        assert!(meter(&dir.path().join(".exe")).is_err());
        let folder = dir.path().join("folder.exe");
        fs::create_dir(&folder).unwrap();
        assert!(meter(&folder).unwrap_err().contains("unused"));
    }

    #[test]
    fn seeded_a_download_needs_an_app_id_at_check_time() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("app.contract");
        fs::write(
            &path,
            r#"component App:
  mutation photo as shape string
  action show:
    send photo = ask("first")
  view:
    button "Show" press=show
"#,
        )
        .unwrap();
        fs::write(
            root.join("app.ts"),
            r#"import { fetch } from "exact:http";
export const grants = `net.fetch https://photos.example.com
fs.write app:/data/photos`;
export function ask(token: string): string {
  const reply = fetch("https://photos.example.com/thumbs/1", {
    headers: { Authorization: "Bearer " + token },
    exactBodyTo: "app:/data/photos/7/1.png"
  });
  if (!reply.exactBodyTo) throw new Error("Could not load the thumbnail");
  return reply.exactBodyTo.path;
}
"#,
        )
        .unwrap();
        let compiled = contract::CompileSession::new()
            .compile_path_ported_for_target(&path, "windows")
            .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
        let contract::PortCompiled::Ordinary(plan, map) = compiled else {
            panic!()
        };
        let found = check(root, &map, &plan, false);
        assert!(
            found.iter().any(|r| r.message.contains("Set app.id")),
            "{found:?}"
        );
        fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"org.example.photos","name":"Photos"}}"#,
        )
        .unwrap();
        let found = check(root, &map, &plan, false);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn setup_needs_each_general_program_and_no_picture_cache() {
        let without = |missing: api::Runner| {
            general(|runner| match runner == missing {
                true => Err(runner.program()),
                false => Ok(PathBuf::new()),
            })
        };
        without(api::Runner::PictureCache).unwrap();
        without(api::Runner::Standard).unwrap_err();
        without(api::Runner::Sockets).unwrap_err();
    }

    #[test]
    fn seeded_a_runner_built_before_a_rule_needs_a_rebuild() {
        let runner = api::Runner::Script;
        let path = PathBuf::from(runner.program());
        for old in [
            "exact-windows/0.1.0/script/763870ce53f5b7d4",
            "exact-windows/0.1.0/script/ae220522f665294a",
            "exact-windows/0.1.0/script/ee57c7e01193c027",
            "exact-windows/0.1.0/script/d9fb127578d5d4e2",
            "exact-windows/0.1.0/script/a6109ab78a520d91",
        ] {
            let error = verify_runner(runner, false, path.clone(), Some(old.into())).unwrap_err();
            assert!(error.contains("from another version"), "{error}");
            assert!(error.contains("cargo build --release -p exact-windows-app --bin exact-windows-script --features script"), "{error}");
        }
        assert_eq!(
            verify_runner(runner, false, path.clone(), Some(api::protocol(runner))),
            Ok(path)
        );
    }

    fn folder(root: &Path, name: &str, text: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        let mut package = Sha256::digest(text).to_vec();
        package.extend_from_slice(text.as_bytes());
        fs::write(dir.join(PACKAGE), package).unwrap();
        fs::write(dir.join("Notes.exe"), text).unwrap();
        dir
    }

    fn program(dir: &Path) -> String {
        fs::read_to_string(dir.join("Notes.exe")).unwrap()
    }

    #[test]
    fn only_an_app_with_a_canvas_builds_a_surface_library() {
        let apps = contract::root::checkout().join("apps");
        let meter = compile(&apps.join("surface-meter"), false).unwrap();
        assert_eq!(meter.runner, api::Runner::Standard);
        assert!(meter.modules.is_some());
        assert_eq!(meter.surfaces.unwrap().rows["meter"], "meter_view::Meter");
        let hello = compile(&apps.join("hello"), false).unwrap();
        assert!(hello.modules.is_none() && hello.surfaces.is_none());
    }

    #[test]
    fn seeded_equal_packages_keep_the_window() {
        let built = |host: &str, text: &str| {
            let dir = tempfile::tempdir().unwrap();
            let package = dir.path().join(PACKAGE);
            fs::write(&package, text).unwrap();
            Product {
                surface: SurfaceBuild::default(),
                host: dir.path().join(host),
                dir,
                package,
                keeps: true,
            }
        };
        use stage::Product as _;
        let shown = built("plain", "one");
        assert!(shown.same(&built("plain", "one")));
        let mut changed = built("plain", "one");
        changed.surface.digest = Some([1; 32]);
        assert!(!shown.same(&changed));
        assert!(!shown.same(&built("plain", "two")));
        assert!(!shown.same(&built("standard", "one")));
        assert!(!shown.same(&built("/installed/plain", "one")));
    }

    #[test]
    fn seeded_a_build_replaces_only_a_folder_it_made() {
        let root = tempfile::tempdir().unwrap();
        let dest = folder(root.path(), "Notes", "old");
        let next = folder(root.path(), "next", "new");
        publish(&next, &dest, "Notes.exe", None).unwrap();
        assert_eq!(program(&dest), "new");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

        // The library of a module that the next build no longer has.
        let library = "exact_module_meter.dll";
        fs::write(dest.join(library), "").unwrap();
        fs::write(dest.join("surface.dll"), "").unwrap();
        let next = folder(root.path(), "next", "new");
        publish(&next, &dest, "Notes.exe", None).unwrap();
        assert!(!dest.join(library).exists());
        assert!(!dest.join("surface.dll").exists());

        // A running program refuses to be written, as one held this way does.
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let running = dest.join("Notes.exe");
            let shared = 1 | 4;
            let held = fs::File::options()
                .read(true)
                .share_mode(shared)
                .open(&running);
            let next = folder(root.path(), "busy", "newer");
            let error = publish(&next, &dest, "Notes.exe", None).unwrap_err();
            assert!(error.contains("Close Notes.exe"), "{error}");
            assert_eq!(program(&dest), "new");
            drop(held);

            // A service of Windows reads the new program for a moment.
            let next = folder(root.path(), "scanned", "newer");
            let read = fs::File::options()
                .read(true)
                .share_mode(shared)
                .open(next.join("Notes.exe"));
            let mut scan = Some(read.unwrap());
            let dest = root.path().join("Scanned");
            settle(&next, &dest, || scan.take().is_some()).unwrap();
            assert!(scan.is_none());
            assert_eq!(program(&dest), "newer");
        }

        fs::write(dest.join("letter.txt"), "mine").unwrap();
        let next = folder(root.path(), "next", "newer");
        let error = publish(&next, &dest, "Notes.exe", None).unwrap_err();
        assert!(error.contains("letter.txt"), "{error}");

        // A folder can have the name of a file that a build writes.
        let dest = root.path().join("Other");
        fs::create_dir_all(dest.join(PACKAGE)).unwrap();
        fs::write(dest.join(PACKAGE).join("letter.txt"), "mine").unwrap();
        publish(
            &folder(root.path(), "last", "new"),
            &dest,
            "Notes.exe",
            None,
        )
        .unwrap_err();
        assert!(dest.join(PACKAGE).join("letter.txt").exists());

        // Another program can have the app's name, and another app's package can be there.
        for (name, gone) in [("Lone", PACKAGE), ("Mail", "Notes.exe")] {
            let dest = folder(root.path(), name, "mine");
            fs::remove_file(dest.join(gone)).unwrap();
            let next = folder(root.path(), &format!("{name} next"), "new");
            publish(&next, &dest, "Notes.exe", None).unwrap_err();
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
            assert!(!dest.join(gone).exists());
        }
    }

    /// A zip file with `text` as its contents and `names` as its list of entries.
    fn listing(text: &str, names: &[&str]) -> Vec<u8> {
        let mut zip = text.as_bytes().to_vec();
        for name in names {
            let mut entry = [0; 46];
            entry[..4].copy_from_slice(b"PK\x01\x02");
            entry[28] = name.len() as u8;
            zip.extend(entry);
            zip.extend(name.as_bytes());
        }
        let mut end = [0; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[10] = names.len() as u8;
        end[16] = text.len() as u8;
        zip.extend(end);
        zip
    }

    #[test]
    fn seeded_the_window_follows_a_package_that_the_app_imports() {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("node_modules/@shared/tea");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("index.ts"), "export const a = 1;").unwrap();
        fs::write(
            root.path().join("app.ts"),
            "export { a } from '@shared/tea';",
        )
        .unwrap();
        let mut inputs = watch(root.path());
        fs::write(package.join("index.ts"), "export const a = 100;").unwrap();
        let mut builds = 0;
        inputs.rebuild(false, |_| builds += 1);
        assert_eq!(builds, 1);
    }

    #[test]
    fn seeded_a_failed_archive_leaves_the_previous_release() {
        let root = tempfile::tempdir().unwrap();
        let dest = folder(root.path(), "Notes", "old");
        let zip = archive(&dest);
        let holds = |text| listing(text, &["Notes/", "Notes/app.exact", "Notes/Notes.exe"]);
        let next = folder(root.path(), "next", "new");
        let made = root.path().join("made.zip");
        let publish = || publish(&next, &dest, "Notes.exe", Some((&made, &zip)));
        // Another file can have the archive's name.
        let mine = ["Notes/app.exact", "Notes/Notes.exe", "Notes/letter.txt"];
        let mail = ["Mail/app.exact", "Mail/Mail.exe"];
        for other in [
            b"photos".to_vec(),
            listing("mine", &mine),
            listing("mail", &mail),
        ] {
            fs::write(&zip, &other).unwrap();
            let error = publish().unwrap_err();
            assert!(error.contains("not part of the app's build"), "{error}");
            assert_eq!(fs::read(&zip).unwrap(), other);
        }
        let holds_app = |names: &[&str]| is_archive(&listing("", names), "Été");
        assert!(holds_app(&["Été/app.exact", "Été/Été.exe"]));
        assert!(!holds_app(&["Mail/app.exact", "Mail/Mail.exe"]));
        assert!(!holds_app(&["Été/app.exact", "Été/Étés.exe"]));
        let with = |library| ["Été/app.exact", library, "Été/Été.exe"];
        assert!(holds_app(&with("Été/exact_module_meter.dll")));
        assert!(!holds_app(&with("Mail/exact_module_meter.dll")));
        assert!(!holds_app(&with("Été/meter.dll")));
        assert!(!holds_app(&with("Été/exact_module_meter/other.dll")));
        // `é` in code page 437, `メモ` in 932, and a quotation mark that became an apostrophe.
        assert!(named(b"Caf\x82", "Café") && named(b"\x83\x81\x83\x82", "メモ"));
        assert!(named(b"Bob's", "Bob’s") && !named(b"Rob's", "Bob’s"));
        fs::write(&zip, holds("old")).unwrap();
        publish().unwrap_err();
        assert_eq!(program(&dest), "old");
        assert_eq!(fs::read(&zip).unwrap(), holds("old"));
        fs::write(&made, holds("new")).unwrap();
        publish().unwrap();
        assert_eq!(program(&dest), "new");
        assert_eq!(fs::read(&zip).unwrap(), holds("new"));
    }

    #[test]
    fn seeded_a_build_that_cannot_return_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let old = tempfile::tempdir_in(root.path()).unwrap();
        folder(old.path(), "app", "old");
        let taken = folder(root.path(), "Notes", "new");
        assert_eq!(program(&restore(old, &taken).unwrap()), "old");
        let old = tempfile::tempdir_in(root.path()).unwrap();
        folder(old.path(), "app", "older");
        let free = root.path().join("Free");
        assert_eq!(restore(old, &free), None);
        assert_eq!(program(&free), "older");
    }
}
