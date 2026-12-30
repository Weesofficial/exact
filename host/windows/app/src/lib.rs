//! Load the package beside this program, check it and run it (LLP 1271.000).
#[cfg(all(windows, feature = "login-item"))]
pub mod login;
#[cfg(feature = "modules")]
pub mod modules;
#[cfg(feature = "standard")]
pub mod saved;
#[cfg(windows)]
mod window;

use exact_plan::{Plan, Value};
use exact_windows::{Answer, Calls, Program, Sources};
#[cfg(feature = "standard")]
use exact_windows_api::writes;
use exact_windows_api::{App, Runner};
use std::{ffi::OsString, path::PathBuf};

pub const PACKAGE: &str = "app.exact";

/// What the command line asks of a packaged app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    Protocol,
    /// Check the package without opening a window.
    Verify,
    /// Report the first frame to the parent, and close when it does.
    Dev,
    Open,
}

/// `--verify` and `--dev` can name a package. Windows can hold a new copy of an
/// unsigned program for a virus scan, so `exact dev` runs the installed one.
pub type Asked = (Request, Option<PathBuf>);

pub fn request(mut args: impl Iterator<Item = OsString>) -> Result<Asked, String> {
    let (first, package) = (args.next(), args.next().map(PathBuf::from));
    let request = match first.as_deref() {
        None => Request::Open,
        #[cfg(feature = "login-item")]
        Some(arg) if arg == exact_windows::LOGIN_ARGUMENT => Request::Open,
        Some(arg) if arg == "--protocol" => Request::Protocol,
        Some(arg) if arg == "--verify" => Request::Verify,
        Some(arg) if arg == "--dev" => Request::Dev,
        Some(_) => return Err("unknown argument. Use --protocol, --verify or --dev.".into()),
    };
    let extra = package.is_some() && !matches!(request, Request::Verify | Request::Dev);
    if extra || args.next().is_some() {
        return Err("too many arguments".into());
    }
    Ok((request, package))
}

/// Everything this program keeps for an app is under one folder.
#[cfg(any(windows, feature = "standard"))]
pub(crate) fn folder(app: &App) -> Result<PathBuf, String> {
    let data = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let data = PathBuf::from(data);
    if !data.is_absolute() {
        return Err("LOCALAPPDATA is not a full path".into());
    }
    let space = if app.dev { "dev" } else { "apps" };
    Ok(data.join("Exact").join(space).join(&app.id))
}

#[cfg(any(feature = "canvas-capture", feature = "query-files"))]
fn file_roots(app: &App) -> Result<[PathBuf; 3], String> {
    let data = folder(app)?;
    // App ids contain a dot, so these siblings cannot be another app's data.
    let cache = data.with_file_name("cache").join(&app.id);
    let tmp = data.with_file_name("tmp").join(&app.id);
    Ok([data, cache, tmp])
}

/// What the standard program gives a page: its pictures, its requests and what
/// it keeps on this computer.
#[derive(Default)]
pub struct Standard {
    #[cfg(feature = "surfaces")]
    surface: Option<exact_windows::SurfaceLibrary>,
    #[cfg(feature = "standard")]
    pub artwork: Option<std::sync::Arc<exact_windows::Artwork>>,
    /// The font files that the plan declares.
    #[cfg(feature = "standard")]
    pub fonts: Option<std::sync::Arc<exact_windows::Fonts>>,
    #[cfg(feature = "standard")]
    app: Option<App>,
    /// The part of app.json that the window library reads.
    #[cfg(feature = "standard")]
    manifest: String,
    #[cfg(feature = "standard")]
    kept: Option<Kept>,
    /// How to ask the system for the date, zone and locale.
    #[cfg(feature = "standard")]
    pub place: Option<exact_windows::place::Read>,
    #[cfg(feature = "script")]
    pub script: Option<exact_windows::Script<std::sync::Arc<exact_windows::AppFiles>>>,
    #[cfg(feature = "modules")]
    pub modules: Option<exact_windows::modules::Services>,
    #[cfg(feature = "queries")]
    queries: Option<Box<modules::Provider>>,
    #[cfg(feature = "web")]
    pub web: Option<std::sync::Arc<exact_windows::frames::Web>>,
}

#[cfg(feature = "standard")]
struct Kept {
    settings: std::sync::Arc<saved::Settings>,
    folder: std::sync::Arc<saved::Folder>,
    notify: Notify,
}

/// Tells the person something, and returns when they have read it.
pub type Notify = fn(&str);

#[cfg(feature = "standard")]
impl Standard {
    /// Downloads and pictures must resolve an app address in the same folder.
    #[cfg(feature = "script")]
    pub fn script_files(&mut self, folder: Result<PathBuf, String>) {
        if let Some(script) = &self.script {
            if let Some(artwork) = &mut self.artwork {
                std::sync::Arc::make_mut(artwork).folder = folder.as_ref().ok().cloned();
            }
            exact_windows::Requests::keep(&script.files, folder);
        }
    }

    /// Keep the app's values, rows and unfinished writes in `folder`.
    pub fn keep(&mut self, folder: saved::Folder, notify: Notify) -> Result<(), String> {
        let failed = move |e: String| notify(&format!("A setting could not be saved. {e}"));
        let settings = std::sync::Arc::new(saved::Settings::open(&folder, failed)?);
        let folder = std::sync::Arc::new(folder);
        // A cancelled provider can write until the process ends, so nothing frees the folder
        // earlier.
        #[cfg(feature = "modules")]
        if self.modules.is_some() {
            std::mem::forget(folder.clone());
        }
        self.kept = Some(Kept {
            settings,
            folder,
            notify,
        });
        Ok(())
    }
}

#[cfg(feature = "script")]
impl Drop for Standard {
    fn drop(&mut self) {
        if let Some(script) = &self.script {
            script.revoke_files();
        }
    }
}

impl Calls for Standard {
    #[cfg(feature = "script")]
    fn picked(
        &self,
        name: &str,
        copy: &std::sync::Arc<std::fs::File>,
        bytes: std::ops::Range<u64>,
    ) {
        if let Some(script) = &self.script {
            script.picked(name, copy, bytes);
        }
    }

    #[cfg(any(feature = "modules", feature = "script"))]
    fn cancellable() -> bool {
        true
    }

    #[cfg(any(feature = "modules", feature = "script"))]
    fn cancel(&mut self, key: u64) {
        #[cfg(feature = "modules")]
        if let Some(modules) = &mut self.modules {
            modules.cancel(key);
        }
        #[cfg(feature = "queries")]
        if let Some(worker) = self.queries.as_mut().and_then(|q| q.worker.as_mut()) {
            worker.cancel(key);
        }
        #[cfg(feature = "script")]
        if let Some(script) = &mut self.script {
            script.cancel(key);
        }
    }

    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        #[cfg(feature = "modules")]
        if let Some(modules) = self.modules.as_mut().filter(|m| {
            #[cfg(feature = "script")]
            if m.runs_script() {
                return true;
            }
            m.answers(source)
        }) {
            modules
                .foreground
                .set(modules::foreground(std::process::id()));
            return modules.call(source, args, answer);
        }
        #[cfg(feature = "script")]
        if let Some(script) = &mut self.script {
            return script.call(source, args, answer);
        }
        #[cfg(feature = "queries")]
        if let Some(worker) = self.queries.as_mut().and_then(|q| q.worker.as_mut()) {
            return worker.call(source, args, answer);
        }
        ().call(source, args, answer);
    }

    #[cfg(feature = "streams")]
    fn event_streams(&self) -> Option<exact_windows::Streams> {
        Some(exact_windows::streams(&self.app.as_ref()?.streams))
    }

    #[cfg(feature = "standard")]
    fn settings(&self) -> Option<std::sync::Arc<dyn exact_core_plan::RootSettings>> {
        Some(self.kept.as_ref()?.settings.clone())
    }

    #[cfg(feature = "standard")]
    fn place(&mut self) -> Option<exact_windows::place::Read> {
        self.place.take()
    }
}

impl Sources for Standard {
    #[cfg(feature = "canvas-capture")]
    fn capture_files(&self) -> Option<([PathBuf; 3], String)> {
        let app = self.app.as_ref()?;
        Some((
            file_roots(app).ok()?,
            app.grants
                .iter()
                .map(String::as_str)
                .filter(|line| App::capture_write(line))
                .collect::<Vec<_>>()
                .join("\n"),
        ))
    }
    #[cfg(feature = "surfaces")]
    fn surface_library(&self) -> Option<exact_windows::SurfaceLibrary> {
        self.surface.clone()
    }

    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;

    #[cfg(any(feature = "queries", feature = "script"))]
    fn answers(&self, _name: &str) -> bool {
        #[cfg(feature = "queries")]
        if let Some(queries) = &self.queries {
            return queries.names.contains(&_name);
        }
        #[cfg(feature = "script")]
        if self.script.is_some() {
            return true;
        }
        #[cfg(all(feature = "modules", feature = "script"))]
        if self.modules.as_ref().is_some_and(|m| m.runs_script()) {
            return true;
        }
        false
    }

    #[cfg(feature = "modules")]
    fn modules(&self) -> bool {
        self.modules.is_some()
    }

    #[cfg(feature = "standard")]
    const FORMS: bool = true;
    #[cfg(feature = "standard")]
    const OUTSIDE: bool = true;
    #[cfg(feature = "standard")]
    const FILE_VIEWER: bool = true;
    #[cfg(feature = "standard")]
    fn preview_files(&self) -> Option<(PathBuf, String)> {
        let app = self.app.as_ref()?;
        let grants: Vec<_> = app.preview_reads().collect();
        Some((folder(app).ok()?, grants.join("\n")))
    }
    #[cfg(feature = "standard")]
    const TEXT_EXPORT: bool = true;

    #[cfg(feature = "standard")]
    fn output_manifest(&self) -> Option<&str> {
        Some(&self.manifest)
    }

    #[cfg(feature = "standard")]
    fn artwork(&self) -> Option<&std::sync::Arc<exact_windows::Artwork>> {
        self.artwork.as_ref()
    }

    #[cfg(feature = "standard")]
    fn fonts(&self) -> Option<&std::sync::Arc<exact_windows::Fonts>> {
        self.fonts.as_ref()
    }

    #[cfg(feature = "web")]
    fn web(&self) -> Option<&std::sync::Arc<exact_windows::frames::Web>> {
        self.web.as_ref()
    }

    /// The package's admission checked each request.
    #[cfg(feature = "standard")]
    fn answers_http(&self, _: &Plan) -> bool {
        self.app.is_some()
    }

    #[cfg(feature = "standard")]
    fn http(
        &self,
        plan: &Plan,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Option<Box<dyn exact_windows::Http>>, String> {
        #[cfg(feature = "picture-cache")]
        if let Some(cache) = self
            .app
            .as_ref()
            .and_then(|app| app.picture_cache.as_deref())
        {
            let kept = self.kept.as_ref().ok_or("the app has no folder")?;
            let root = kept.folder.path.join("pictures");
            return Ok(Some(Box::new(exact_windows::Reads::cached(
                root,
                cache.clone(),
            )?)));
        }
        let local = self.app.as_ref().and_then(|app| app.local.clone());
        if local.is_none() && !writes(plan) {
            return Ok(None);
        }
        let kept = self.kept.as_ref().ok_or("the app has no folder")?;
        if let Some(local) = local {
            let rows = Box::new(kept.folder.entry("rows"));
            return Ok(Some(Box::new(exact_windows::Local::over(rows, local)?)));
        }
        let service = exact_windows::Service::over(Box::new(kept.folder.entry("write")), plan)?;
        let (notify, answered) = (kept.notify, wake.clone());
        let notice = move |notice: exact_windows::Notice| {
            let answered = answered.clone();
            std::thread::spawn(move || {
                notify(&notice.detail);
                let _ = notice.acknowledge.send(());
                answered();
            });
        };
        let window = service.window(1, notice, Default::default(), move || wake())?;
        Ok(Some(Box::new(window)))
    }
}

/// Apply the package's admission, then the window library's own.
pub fn check(bytes: &[u8], runner: Runner) -> Result<(App, Plan, Standard), String> {
    check_linked(bytes, runner, |_, _, _| Ok(()))
}

#[cfg(any(windows, test))]
fn load(
    runner: Runner,
    embedded: Option<&[u8]>,
    named: Option<PathBuf>,
    link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(App, Plan, Standard), String> {
    if let Some(bytes) = embedded {
        if named.is_some() {
            return Err("This executable contains its own app. Omit the package path.".into());
        }
        return check_linked(bytes, runner, link);
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = named.unwrap_or_else(|| program.with_file_name(PACKAGE));
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    check_linked(&bytes, runner, link)
}

#[test]
fn portable_load_uses_only_the_embedded_package() {
    use exact_windows_api::{admit, describe, encode, Art};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter");
    let app = describe(&root, false).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Meter\"\n").unwrap();
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let read = |named| load(runner, Some(&bytes), named, |_, _, _| Ok(()));
    assert_eq!(read(None).unwrap().0.id, app.id);
    assert!(read(Some("other.exact".into()))
        .err()
        .unwrap()
        .contains("Omit the package path"));
}

/// As [`check`], for a program that adds its own parts to the page.
pub fn check_linked(
    bytes: &[u8],
    runner: Runner,
    link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(App, Plan, Standard), String> {
    let (app, plan, _art) = exact_windows_api::decode(bytes, runner)?;
    #[cfg(feature = "script")]
    let script = app.script && exact_core_plan::has_app_sources(&plan);
    // The worker of the modules runs app.ts too, so that it can call them. It has no HTTP client.
    #[cfg(all(feature = "modules", feature = "script"))]
    let joined = script && app.providers.is_some() && !exact_windows_api::sends(&app.module);
    #[cfg(all(not(feature = "modules"), feature = "script"))]
    let joined = false;
    let mut page = Standard {
        #[cfg(feature = "surfaces")]
        surface: None,
        #[cfg(feature = "standard")]
        artwork: match exact_windows::Artwork::needed(&plan)
            || cfg!(any(
                feature = "clipboard-image",
                feature = "clipboard-read-image"
            )) {
            true => Some(
                exact_windows::Artwork::read(_art.pictures, &_art.symbols, &_art.vectors)?.into(),
            ),
            false => None,
        },
        #[cfg(feature = "standard")]
        fonts: match exact_windows::Fonts::needed(&plan) {
            true => Some(exact_windows::Fonts::read(&plan, _art.fonts)?.into()),
            false => None,
        },
        #[cfg(feature = "standard")]
        manifest: serde_json::json!({ "grants": app.grants }).to_string(),
        #[cfg(feature = "standard")]
        app: Some(app.clone()),
        #[cfg(feature = "standard")]
        kept: None,
        #[cfg(feature = "standard")]
        place: None,
        #[cfg(feature = "script")]
        script: match script && !joined {
            true => Some(exact_windows::Script::sending(&plan, app.module.clone())?),
            false => None,
        },
        #[cfg(feature = "modules")]
        modules: None,
        #[cfg(feature = "queries")]
        queries: None,
        #[cfg(feature = "web")]
        web: Some(web(&app, _art.documents)?),
    };
    #[cfg(feature = "script")]
    if page.script.is_some() {
        page.script_files(folder(&app));
    }
    link(&app, &plan, &mut page)?;
    #[cfg(all(feature = "modules", feature = "script"))]
    if let Some(modules) = page.modules.as_mut().filter(|_| joined) {
        exact_js_ibex::IbexAppCarrier::verify_partition(&plan, &app.module, &[])?;
        modules.run_script(&plan, app.module.clone())?;
    }
    match runner {
        Runner::Plain => Program::admit(plan.clone(), &app.start)?,
        _ => Program::admit_with(plan.clone(), &app.start, &page)?,
    };
    Ok((app, plan, page))
}

/// The app's documents, and where WebView2 keeps its files.
#[cfg(feature = "web")]
fn web(
    app: &App,
    documents: std::collections::BTreeMap<u32, Vec<u8>>,
) -> Result<std::sync::Arc<exact_windows::frames::Web>, String> {
    let html = |(at, bytes)| Some((at, String::from_utf8(bytes).ok()?.into()));
    Ok(std::sync::Arc::new(exact_windows::frames::Web {
        documents: documents.into_iter().filter_map(html).collect(),
        #[cfg(windows)]
        folder: folder(app)?.join("webview"),
        #[cfg(not(windows))]
        folder: Default::default(),
        inspect: app.dev,
    }))
}

/// The program's entry. On another system it can only explain itself.
pub fn main(runner: Runner) {
    start(runner, None, |_, _, _, _| Ok(()));
}

fn start(
    runner: Runner,
    embedded: Option<&[u8]>,
    link: impl FnOnce(Request, &App, &Plan, &mut Standard) -> Result<(), String>,
) {
    #[cfg(windows)]
    window::main(runner, embedded, link);
    #[cfg(not(windows))]
    {
        let _ = (embedded, link);
        eprintln!("run {} on Windows", runner.program());
        std::process::exit(1);
    }
}

#[cfg(all(test, feature = "canvas-capture"))]
#[test]
fn capture_files_keeps_only_app_writes() {
    if std::env::var_os("LOCALAPPDATA").is_none() {
        let folder = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .env("LOCALAPPDATA", folder.path())
            .args(["--exact", "capture_files_keeps_only_app_writes"])
            .status()
            .unwrap()
            .success());
        return;
    }
    let mut page = Standard::default();
    page.app = Some(App {
        id: "org.example.ink".into(),
        grants: [
            "fs.write screenshots:/",
            "fs.write app:/data/meter.png",
            "fs.read app:/data",
            "fs.write doc:/chosen",
            "fs.write app:/tmp\nfs.write app:/data",
        ]
        .map(String::from)
        .into(),
        ..Default::default()
    });
    let ([data, cache, tmp], lines) = page.capture_files().unwrap();
    assert!(data.ends_with("Exact/apps/org.example.ink"));
    assert!(cache.ends_with("Exact/apps/cache/org.example.ink"));
    assert!(tmp.ends_with("Exact/apps/tmp/org.example.ink"));
    exact_grants::GrantSet::parse(&lines).unwrap();
    assert_eq!(lines, "fs.write app:/data/meter.png");
}
