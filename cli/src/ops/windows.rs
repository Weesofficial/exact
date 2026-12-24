//! Windows builds stamp a prebuilt program with the app's package (LLP 1271.001).
use super::{dev::watch::InputWatch, stage};
use exact_diag::{ids, Diagnostic};
use exact_op::{Outcome, Request};
use exact_plan::Plan;
use exact_toolchain_api::{plan_host_target, HostEnvironment, ReleasePlatform, Target, TARGET};
use exact_windows_api as api;
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};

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
    let protocol = api::protocol(runner);
    let fix = || {
        let features = match runner {
            api::Runner::Plain => "",
            api::Runner::Standard => " --features standard",
            api::Runner::Script => " --features script",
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

/// Every program an app can need is installed.
pub(super) fn setup() -> Result<(), String> {
    for runner in api::Runner::ALL {
        probe(runner, false)?;
    }
    Ok(())
}

pub(super) fn select_scroll_views(root: &Path, map: &contract::SourceMap, plan: &mut Plan) {
    let app = api::describe(root, false).unwrap_or_default();
    map.select_scroll_views(plan, |plan| api::scrolling(plan, &app));
}

/// What the runner would decline, in the order of the plan.
pub(super) fn check(root: &Path, map: &contract::SourceMap, plan: &Plan) -> Vec<api::Refusal> {
    let described = api::describe(root, false);
    let unnamed = described.as_ref().err().cloned();
    let app = described.unwrap_or_default();
    let mut refusals = match api::admit(plan, &app) {
        Ok(api::Runner::Script) => {
            let compiled = super::linux::compile_script(map, plan, &[], false);
            compiled.err().map(api::Refusal::from).into_iter().collect()
        }
        Ok(_) => Vec::new(),
        Err(refusals) => refusals,
    };
    refusals.extend(api::Art::collect(root, plan).err().unwrap_or_default());
    refusals.extend(unnamed.map(api::Refusal::from));
    refusals
}

struct Package {
    app: api::App,
    runner: api::Runner,
    /// It has a folder, which one process holds at a time.
    keeps: bool,
    bytes: Vec<u8>,
}

fn compile(root: &Path, dev: bool) -> Result<Package, String> {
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
    // The check also reads what a literal argument left out of the plan.
    if let Some((full, map)) = map.unpruned() {
        let mut full = full.clone();
        select_scroll_views(root, map, &mut full);
        api::admit(&full, &app).map_err(listed)?;
        api::Art::collect(root, &full).map_err(listed)?;
    }
    let runner = api::admit(&plan, &app).map_err(listed)?;
    if runner == api::Runner::Script {
        app.module = super::linux::compile_script(&map, &plan, &[], !dev)?;
    }
    let art = api::Art::collect(root, &plan).map_err(listed)?;
    let bytes = api::encode(&app, &plan, &art)?;
    let keeps = api::keeps(&app, &plan);
    Ok(Package {
        app,
        runner,
        keeps,
        bytes,
    })
}

pub(super) const COLLECTION: &str = "Windows cannot open an app with a data collection yet.";

/// Write the package into `dir` and have the installed program read it. A new
/// copy of the program could wait half a minute for a virus scan.
fn pack(package: &Package, host: &Path, dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(PACKAGE);
    fs::write(&path, &package.bytes).map_err(|e| format!("{}: {e}", dir.display()))?;
    let output = Command::new(host)
        .arg("--verify")
        .arg(&path)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(path);
    }
    Err(format!(
        "the installed program refused this app. {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// Write the package, and beside it the program under the app's name.
fn stamp(package: &Package, host: &Path, dir: &Path) -> Result<PathBuf, String> {
    pack(package, host, dir)?;
    let name = package.app.file_name();
    let program = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    fs::copy(host, &program).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(program)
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
            file && (name == PACKAGE || name == program)
        };
        let entries: Result<Vec<_>, _> = fs::read_dir(dest).and_then(|all| all.collect());
        let entries = entries.map_err(|e| format!("{}: {e}", dest.display()))?;
        let package = || fs::read(dest.join(PACKAGE)).is_ok_and(|bytes| api::is_package(&bytes));
        let other = entries.iter().find(|e| !ours(e));
        // A program or a package without the other beside it is somebody else's.
        let whole = entries.len() == 2 && package();
        let other = other.or(entries.first().filter(|_| !whole));
        if let Some(other) = other {
            return Err(foreign(&other.path()));
        }
        let busy = |e: std::io::Error| {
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
    let moved = fs::rename(built, dest).map_err(|e| (e, dest));
    let moved = moved.and_then(|()| {
        let Some((made, at)) = archive else {
            return Ok(());
        };
        fs::rename(made, at).map_err(|e| {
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

/// Whether `bytes` is a zip file of one build: `folder` with the package and the program that
/// has the folder's name.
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
    files.retain(|(_, file)| !file.is_empty());
    files.sort_by_key(|(_, file)| *file != PACKAGE.as_bytes());
    matches!(files[..], [(home, package), (beside, program)]
        if home == beside && named(home, folder) && package == PACKAGE.as_bytes()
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
        Outcome::refused(vec![Diagnostic::new(
            ids::CHECK_FINDING,
            format!("Windows build: {error}"),
        )
        .lost("No package was produced.")])
    })
}

fn build_inner(request: &Request) -> Result<Outcome, String> {
    let release = request.flag("release");
    let package = compile(&request.cwd, false)?;
    let mut result = json!({
        "target": "windows",
        "release": release,
        "profile": "direct",
        "build_mode": "local-stamp",
        "signed": false,
        "permits_native_code_ota": false,
        "privacy_manifest": null,
        "symbol_archive": null,
        "host": {"runner": package.runner.program(), "protocol": api::protocol(package.runner)},
    });
    let host = platform().and_then(|()| probe(package.runner, release));
    if request.flag("plan") {
        let blocker = host.err();
        result["state"] = json!(blocker.as_ref().map_or("prepared", |_| "blocked"));
        result["blockers"] = json!(blocker.as_slice());
        let text = match blocker {
            None => "Windows x64 plan admitted".into(),
            Some(why) => format!("The app passes the Windows check. This build is blocked. {why}"),
        };
        return Ok(Outcome::new(result, text));
    }
    let host = host?;
    let name = package.app.file_name();
    let output = request.cwd.join(
        request
            .string("out")
            .unwrap_or("target/exact-windows/build"),
    );
    let staged = fs::create_dir_all(&output)
        .and_then(|()| tempfile::Builder::new().prefix(".app-").tempdir_in(&output))
        .map_err(|e| format!("{}: {e}", output.display()))?;
    let built = staged.path().join(&name);
    fs::create_dir(&built).map_err(|e| e.to_string())?;
    let program = stamp(&package, &host, &built)?;
    let program = program.file_name().unwrap().to_owned();
    let bundle = output.join(&name);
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
    result["product_path"] = json!(program);
    Ok(Outcome::new(result, text))
}

/// The installed program and the package it shows. `dir` holds the package.
struct Product {
    _dir: tempfile::TempDir,
    host: PathBuf,
    package: PathBuf,
    keeps: bool,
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

    fn same(&self, next: &Self) -> bool {
        let bytes = |product: &Self| fs::read(&product.package).ok();
        self.host == next.host && bytes(self).is_some_and(|own| Some(own) == bytes(next))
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
        Err(e) => Outcome::refused(vec![Diagnostic::new(ids::DEV_REFUSED, e)]),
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
        let host = probe(package.runner, false)?;
        let output = root.join("target/exact-windows/dev");
        let dir = fs::create_dir_all(&output)
            .and_then(|()| tempfile::Builder::new().prefix("app-").tempdir_in(&output))
            .map_err(|e| format!("{}: {e}", output.display()))?;
        Ok::<_, String>((package, host, dir))
    };
    if request.flag("once") {
        let (package, host, dir) = compile()?;
        let program = stamp(&package, &host, dir.path())?;
        let _ = dir.keep();
        return Ok((1, Some(program)));
    }
    let build = || {
        let (built, host, dir) = compile()?;
        let package = pack(&built, &host, dir.path())?;
        Ok(Product {
            _dir: dir,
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
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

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
    fn seeded_equal_packages_keep_the_window() {
        let built = |host: &str, text: &str| {
            let dir = tempfile::tempdir().unwrap();
            let package = dir.path().join(PACKAGE);
            fs::write(&package, text).unwrap();
            Product {
                _dir: dir,
                host: host.into(),
                package,
                keeps: true,
            }
        };
        use stage::Product as _;
        let shown = built("plain", "one");
        assert!(shown.same(&built("plain", "one")));
        assert!(!shown.same(&built("plain", "two")));
        assert!(!shown.same(&built("standard", "one")));
    }

    #[test]
    fn seeded_a_build_replaces_only_a_folder_it_made() {
        let root = tempfile::tempdir().unwrap();
        let dest = folder(root.path(), "Notes", "old");
        let next = folder(root.path(), "next", "new");
        publish(&next, &dest, "Notes.exe", None).unwrap();
        assert_eq!(program(&dest), "new");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);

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
