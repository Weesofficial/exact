//! Linux builds stamp a host or link the app's providers (LLP 1231.000).
mod drawing;
mod live;
mod providers;
mod surface;
#[cfg(test)]
mod tests;
mod updates;
use super::{dev::watch::InputWatch, stage};
use exact_diag::{ids, Diagnostic};
use exact_engine_carrier::others_of;
use exact_js_ts_build::{calls, PublicEnv};
use exact_linux_api as api;
use exact_module_schema::local::rust::desktop::PREFIX as MODULE;
use exact_op::{Outcome, Request};
use exact_toolchain_api::{plan_host_target, HostEnvironment, ReleasePlatform, Target, TARGET};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::Duration,
};

fn platform() -> Result<(), String> {
    let host = Target::parse(TARGET).map_err(|e| e.reason)?;
    plan_host_target(host, ReleasePlatform::Linux, HostEnvironment::default())
        .map_err(|e| e.reason)?;
    Ok(())
}

/// Find a presenter, with the optional parts that the app needs.
pub(super) fn probe(provider: api::Provider, needs: &[Part]) -> Result<PathBuf, String> {
    let (path, answer) = stage::installed(provider.runner());
    let protocol = provider.protocol();
    let linked = answer.as_deref().and_then(|a| a.strip_prefix(&protocol));
    let Some(linked) = linked.filter(|parts| parts.is_empty() || parts.starts_with('+')) else {
        return Err(absent(&path));
    };
    match needs.iter().find(|(part, _)| !linked.contains(part)) {
        Some((_, repair)) => Err(format!("{}: {repair}", path.display())),
        None => Ok(path),
    }
}

/// The end of a protocol that names an optional part, and how to get it.
type Part = (&'static str, &'static str);

fn parts(app: &api::App, plan: &exact_plan::Plan) -> Vec<Part> {
    let tray = api::status_item(plan).then_some((api::TRAY, api::TRAY_REPAIR));
    let reader = api::iframe(plan).then_some((api::READER, api::READER_REPAIR));
    let links = api::opens_browser(plan).then_some((api::LINKS, api::LINKS_REPAIR));
    let turns = exact_core_plan::plan_reads_orientation(plan);
    let turns = turns.then_some((api::ORIENTATION, api::ORIENTATION_REPAIR));
    let surface = app.surfaces.is_some();
    let surface = surface.then_some((api::surfaces::PART, api::surfaces::REPAIR));
    let video = api::videos::used(plan).then_some((api::videos::PART, api::videos::REPAIR));
    let streams = !app.streams.is_empty();
    let streams = streams.then_some((api::STREAMS, api::STREAMS_REPAIR));
    let sockets = api::sockets(&app.streams);
    let sockets = sockets.then_some((api::SOCKETS, api::SOCKETS_REPAIR));
    let clock = api::clock(app, plan).then_some((api::CLOCK, api::CLOCK_REPAIR));
    let context = api::context_part(app, plan);
    let context = context.then_some((api::CONTEXT, api::CONTEXT_REPAIR));
    let secrets = api::live::keeps_secrets(app);
    let secrets = secrets.then_some((api::live::SECRETS, api::live::SECRETS_REPAIR));
    let files = api::live::keeps_files(app);
    let files = files.then_some((api::live::FILES, api::live::FILES_REPAIR));
    let parts = tray.into_iter().chain(reader).chain(surface).chain(context);
    parts
        .chain(links)
        .chain(turns)
        .chain(video)
        .chain(streams)
        .chain(sockets)
        .chain(clock)
        .chain(secrets)
        .chain(files)
        .collect()
}

fn probe_runner(runner: &str, protocol: &str) -> Result<PathBuf, String> {
    let (path, answer) = stage::installed(runner);
    if answer.as_deref() == Some(protocol) {
        return Ok(path);
    }
    Err(absent(&path))
}

fn absent(path: &Path) -> String {
    format!(
        "install the matching Linux toolchain and GTK 4 for {}",
        path.display()
    )
}

struct Product {
    dir: tempfile::TempDir,
    /// The Debian package and the packages that it depends on.
    package: Option<(PathBuf, String)>,
    provider: api::Provider,
    keeps: bool,
    /// The files that only the build could tell are its inputs.
    read: BTreeSet<PathBuf>,
}
impl Product {
    fn executable(&self) -> PathBuf {
        self.dir.path().join("app")
    }
}

fn collection(
    map: &contract::SourceMap,
    bytes: Vec<u8>,
    plan: &exact_plan::collection::CollectionPlan,
    dev: bool,
    release: bool,
) -> Result<(api::App, exact_plan::Plan), api::Refusals> {
    let declaration = plan.declaration();
    if declaration.authority == exact_plan::collection::SERVED {
        return Err(format!(
            "Linux cannot load the served collection `{}`. Use a device-local `origin` collection or target macOS.",
            declaration.name
        ).into());
    }
    if exact_core_plan::native_tables::plan_uses_transfers(plan.plan()) {
        return Err(format!(
            "A Linux window with the collection `{}` cannot drag. Remove the drag sources and drop targets from the Linux entry, and move the item with a button.",
            declaration.name
        ).into());
    }
    let root = map.compiled_app_root();
    let manifest = contract::Manifest::read(root)?;
    let streams = match plan.account_partition() {
        Some(_) => manifest.stream_rows(plan.plan(), dev)?,
        None => manifest.native_streams(plan.plan(), false, false)?,
    };
    if updates::setting(root, plan.plan())?.is_some() {
        return Err("Linux updates do not support collections.".into());
    }
    let drawing = drawing::setting(root)?;
    let reminders = api::providers::reminders(plan.plan());
    if reminders {
        providers::check_settings(plan.plan(), drawing.is_some())?;
    }
    if drawing.is_some() {
        return Err("Linux drawings need an ordinary Contract app.".into());
    }
    let account = plan.account_partition().is_some();
    if reminders && account {
        return Err("Use scheduleLocal, cancelLocal or setAppBadge with a device-local collection on Linux. Omit the account partition.".into());
    }
    let clipboard = api::providers::clipboard(plan.plan());
    if reminders || clipboard && !account {
        let app = providers::window(map, plan.plan(), dev, release, Some(bytes))?;
        return Ok((app, plan.plan().clone()));
    }
    let script = root.join("app.ts").exists();
    if script
        && (root.join("app.ibc").exists()
            || exact_static_web::rust_snapshot::package(root)
                .map_err(|e| e.detail)?
                .is_some())
    {
        return Err(
            "Use app.ts without bundled bytecode or a Rust worker in a Linux collection.".into(),
        );
    }
    if !account {
        if !script {
            return api::origin::describe(root, bytes, dev);
        }
        if !contract::kept_secret_names(root).is_empty() {
            return Err("Use app.ts without secrets in a Linux device collection.".into());
        }
        let module = compile_script(calls::compile, map, plan.plan(), &[], release)?;
        return api::origin::describe_script(root, bytes, dev, module);
    }
    let auth = manifest.auth()?.ok_or(
        "A Linux account partition needs an oauth2-pkce or password auth block in app.json",
    )?;
    let kept = contract::kept_secret_names(root);
    if auth.user_info_endpoint.is_some()
        || root.join("app.ibc").exists()
        || kept.iter().any(|s| *s != auth.secret)
    {
        return Err("Use only the declared sign-in secret and omit auth.userInfoEndpoint and bundled bytecode in a Linux account collection.".into());
    }
    let config = api::account::AuthConfig {
        grant: match auth.password {
            true => api::account::Grant::Password,
            false => api::account::Grant::Code,
        },
        issuer: auth.issuer,
        authorization_endpoint: auth.authorization_endpoint,
        token_endpoint: auth.token_endpoint,
        client_id: auth.client_id,
        scopes: auth.scopes,
        callback_uri: auth.callback,
        access_secret: auth.secret,
        token_request: auth
            .token_request
            .map(serde_json::from_value)
            .transpose()
            .map_err(|error| format!("app.json auth.tokenRequest: {error}"))?,
    };
    let module = script
        .then(|| compile_script(calls::compile, map, plan.plan(), &[], release))
        .transpose()?;
    let linked = clipboard
        .then(|| providers::input(root, plan.plan()))
        .transpose()?;
    api::account::prepare(root, bytes, config, dev, module, linked, &streams)
}

pub(super) fn check_collection(
    map: &contract::SourceMap,
    bytes: Vec<u8>,
    plan: &exact_plan::collection::CollectionPlan,
) -> Result<(), api::Refusals> {
    let (app, plan) = collection(map, bytes, plan, false, false)?;
    let more = surface::library(map, &plan, &app)?.is_some();
    Ok(draws(map.compiled_app_root(), &app, more)?)
}

/// Refuses what the uniform renderer does not draw on Linux yet (LLP 1172.023.007 D18). `more` says
/// whether the app has canvases or signed updates.
fn draws(root: &Path, app: &api::App, more: bool) -> Result<(), String> {
    let plain = matches!(&app.payload, Some(api::Payload::Providers(data)) if data.collection.is_none() && data.queries.is_none());
    if plain && !more || !providers::uniform(root)? {
        return Ok(());
    }
    Err("The uniform renderer draws no Linux app with a canvas, a collection, live activities, a Rust query worker or signed updates yet. Remove `renderer` from app.json.".into())
}

pub(super) fn select_scroll_views(map: &contract::SourceMap, plan: &mut exact_plan::Plan) {
    map.select_scroll_views(plan, |p| check(map, p).err().map(String::from));
}

pub(super) fn check(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
) -> Result<api::App, api::Refusals> {
    if let Some(setting) = updates::setting(map.compiled_app_root(), plan)? {
        let (app, _) = setting.prepare(map, plan, None)?;
        draws(map.compiled_app_root(), &app, true)?;
        return Ok(app);
    }
    let (app, _) = ordinary(map, plan, false, None)?;
    let more = surface::library(map, plan, &app)?.is_some();
    draws(map.compiled_app_root(), &app, more)?;
    Ok(app)
}

fn ordinary(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, Option<exact_plan::Plan>), api::Refusals> {
    let manifest = contract::Manifest::read(map.compiled_app_root())?;
    let streams = manifest.native_streams(plan, true, dev)?;
    let (mut app, folded) = described(map, plan, dev, release)?;
    app.streams = streams;
    app.drag_reads = drag_reads(map, plan, &app)?;
    live::pin(map.compiled_app_root(), &mut app)?;
    Ok((app, folded))
}

/// The `fs.read` lines that open the app files a link drags, or why a path in the source has none.
fn drag_reads(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    app: &api::App,
) -> Result<String, String> {
    use exact_core_plan::{vocab::PropId, BindingKey};
    use exact_grants::{Grant, GrantSet, Operation};
    if !plan
        .bindings
        .iter()
        .any(|b| b.is_prop(PropId::TransferFiles))
    {
        return Ok(String::new());
    }
    let saves = app.provider(plan) == api::Provider::DataTransfer(api::DataWindow::ScriptHttp);
    let lines = if saves {
        let source = super::check_admit::read_entry(map.compiled_app_root());
        let source = source.map_err(|e| format!("app.ts: {e}"))?;
        let export = exact_js_ts_build::check_app_grants(&source).map_err(|e| e.message)?;
        export.map_or(String::new(), |e| e.files.join("\n"))
    } else {
        String::new()
    };
    let grants = GrantSet::parse(&lines)?;
    for path in map.drag_paths() {
        let name = &path.text;
        if !name.starts_with("app:") {
            continue;
        }
        if !saves {
            return Err(format!(
                "Linux drags `{name}` only in an app whose app.ts uses `exact:http`, which can save a reply there."
            ));
        }
        let granted = match path.whole {
            true => grants.permits(&Operation::FsRead { path: name.clone() }),
            // A line helps when it covers one of the paths below `app:/data/` that start so.
            false => {
                let data = "app:/data/";
                let start = if data.starts_with(name) { data } else { name };
                grants.iter().any(|grant| {
                    let Grant::FsRead(prefix) = grant else {
                        return false;
                    };
                    let folder = prefix.components().join("/") + "/";
                    start.starts_with(&folder) || folder.starts_with(start)
                })
            }
        };
        if !granted {
            return Err(format!(
                "A link drags `{name}`, which app.ts does not let the app read. Add a line such as `fs.read app:/data` to its `grants`."
            ));
        }
    }
    Ok(lines)
}

fn described(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, Option<exact_plan::Plan>), api::Refusals> {
    use exact_static_web::rust_snapshot;
    let root = map.compiled_app_root();
    let drawing = drawing::setting(root)?;
    if api::providers::reminders(plan) {
        providers::check_settings(plan, drawing.is_some())?;
        return Ok((
            providers::window(map, plan, dev, release.is_some(), None)?,
            None,
        ));
    }
    let package = rust_snapshot::package(root).map_err(|e| e.detail)?;
    if let Some(drawing) = drawing {
        let name = package
            .as_deref()
            .ok_or("A Linux drawing needs rust.module.package.")?;
        let app = drawing.prepare(root, plan, name, release)?;
        return Ok((app, None));
    }
    if api::services::sends(plan) {
        if let Some(name) = &package {
            live::selection(root, name)?;
        }
        let app = api::activity::product(root, plan, dev, package.as_deref(), release)?;
        return Ok((app, None));
    }
    if exact_core_plan::clipboard_writer_required(plan)
        || plan
            .modules
            .iter()
            .any(|m| plan.str(m.package).starts_with("local/"))
        || plan
            .views
            .iter()
            .any(|v| plan.str(v.package).starts_with("local/"))
        || providers::uniform(root)?
    {
        let app = providers::describe(map, plan, dev, release.is_some(), package.as_deref())?;
        return Ok((app, None));
    }
    if let Some(package) = package {
        if root.join("logic").exists() {
            live::selection(root, &package)?;
            return Ok((
                api::live::product(root, plan, dev, &package, release)?,
                None,
            ));
        }
        let folded = rust_snapshot::apply(root, &package, plan).map_err(|e| {
            if e.id == "web.rust-bake-carrier" {
                let source = e.source.as_deref().unwrap_or("This source");
                return format!(
                    "A snapshot cannot serve live Rust queries. {source} needs runtime arguments, refresh or writes."
                );
            }
            format!(
                "Rust snapshot failed. {}. Prepare rust/answers.json with exact-web-bake snapshot APP.",
                e.detail
            )
        })?;
        return Ok((
            api::delivery::product(root, &folded, dev, release)?,
            Some(folded),
        ));
    }
    if !root.join("app.ts").is_file() {
        return Ok((api::delivery::product(root, plan, dev, release)?, None));
    }
    let store = api::documents::read(root, plan)?;
    let native = store.as_ref().map_or(&[][..], |s| s.sources.as_slice());
    let bytes = compile_script(calls::compile, map, plan, native, release.is_some())?;
    Ok((api::script::prepared(root, plan, dev, bytes, store)?, None))
}

pub(super) fn compile_script(
    compile: impl Fn(&Path, &str, &[String], bool, &PublicEnv) -> Result<Vec<u8>, String>,
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    native: &[String],
    release: bool,
) -> Result<Vec<u8>, String> {
    let sources = calls::partition(exact_core_plan::app_sources(plan), native)?;
    if sources.is_empty() {
        return Err("Linux app.ts needs declared app sources".into());
    }
    let declarations = contract::typescript_exporting(plan, None, native)?;
    let env = PublicEnv::for_app(map.app_settings()?, map.api_bases().keys().cloned());
    compile(
        map.compiled_app_root(),
        &declarations,
        &sources,
        release,
        &env,
    )
}

/// What a build adds to the presenter and the package.
#[derive(Default)]
struct Extras {
    updates: Option<updates::Package>,
    surfaces: Option<surface::Library>,
}

fn compile(
    root: &Path,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, exact_plan::Plan, Extras), String> {
    let (app, plan, extras) = compiled(root, dev, release)?;
    let more = extras.surfaces.is_some() || extras.updates.is_some();
    draws(root, &app, more)?;
    Ok((app, plan, extras))
}

fn compiled(
    root: &Path,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, exact_plan::Plan, Extras), String> {
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&root.join("app.contract"), "linux")
        .map_err(|errors| contract::format_compile_errors(&errors))?;
    match compiled {
        contract::PortCompiled::Ordinary(mut plan, map) => {
            select_scroll_views(&map, &mut plan);
            if let Some(setting) = updates::setting(root, &plan)? {
                if release.is_none() {
                    return Err("Use exact build linux --release for an update-enabled app. Use a test channel for rehearsal.".into());
                }
                let (app, package) = setting.prepare(&map, &plan, release)?;
                let extras = Extras {
                    updates: Some(package),
                    ..Default::default()
                };
                return Ok((app, plan, extras));
            }
            let (app, folded) = ordinary(&map, &plan, dev, release)?;
            let extras = Extras {
                surfaces: surface::library(&map, &plan, &app)?,
                ..Default::default()
            };
            Ok((app, folded.unwrap_or(plan), extras))
        }
        contract::PortCompiled::Collection(c) => {
            let (app, plan) = collection(&c.map, c.envelope, &c.plan, dev, release.is_some())?;
            let extras = Extras {
                surfaces: surface::library(&c.map, &plan, &app)?,
                ..Default::default()
            };
            Ok((app, plan, extras))
        }
    }
}

// These providers can present before the old process releases its leases.
fn can_prelaunch(provider: api::Provider) -> bool {
    use api::Provider::*;
    let base = provider.base();
    base.is_facts()
        || base.has_activities()
        || matches!(base, World(_) | Regions | Script | Queries | TimedQueries)
}

fn needs_verification(provider: api::Provider, extended_origin: bool) -> bool {
    use api::Provider::*;
    can_prelaunch(provider)
        || matches!(provider.base(), Account | Providers | Documents)
        || matches!(
            provider,
            OriginCommands
                | OriginScript
                | OriginScriptHttp
                | MotionWindow(api::MotionWindow::Origin)
        )
        || (provider == Origin && extended_origin)
}

/// Whether the plan uses what an installed presenter of the same protocol may not know.
fn plan_needs_verification(plan: &exact_plan::Plan) -> bool {
    use exact_core_plan::{vocab::PropId, BindingKey};
    api::field_groups(plan)
        || api::keydown(plan)
        || plan.bindings.iter().any(|b| b.is_prop(PropId::TabIndex))
        || plan.reads_focus_pairs()
        || plan.reads_event_facts()
        || api::names_client(plan)
        || api::asks_by_post(plan)
        || api::opens_browser(plan)
        || api::reads_with_headers(plan)
        || api::reads_formats(plan)
        || exact_core_plan::uses_motion_results(plan)
}

fn stamp(
    root: &Path,
    output: &Path,
    app: &api::App,
    plan: &exact_plan::Plan,
    release: Option<(&str, &str)>,
    Extras { updates, surfaces }: &mut Extras,
) -> Result<Product, String> {
    let updates = updates.as_mut();
    let provider = app.provider(plan);
    let drawing = provider == api::Provider::DrawingActivities;
    let linked = drawing || provider == api::Provider::Providers;
    let signed = updates.is_some();
    let host = if signed && !drawing {
        Some(probe_runner(
            api::Provider::Live.runner(),
            &api::delivery::package::protocol(),
        )?)
    } else {
        (!linked)
            .then(|| probe(provider, &parts(app, plan)))
            .transpose()?
    };
    let worker = if drawing {
        None
    } else {
        live::build(root, app, release.is_some())?
    };
    let mut read = worker.as_deref().map(others_of).unwrap_or_default();
    let dir = (|| -> std::io::Result<_> {
        fs::create_dir_all(output)?;
        let dir = tempfile::Builder::new().prefix("app-").tempdir_in(output)?;
        let mut drawn;
        let app = if let Some(surfaces) = surfaces {
            drawn = app.clone();
            let sources = surfaces.build(root, dir.path(), &mut drawn);
            read.extend(sources.map_err(std::io::Error::other)?);
            &drawn
        } else {
            app
        };
        let seal = |app: &api::App| -> std::io::Result<Option<api::App>> {
            let Some(worker) = &worker else {
                return Ok(None);
            };
            let sibling = dir.path().join(api::live::FILE);
            fs::copy(worker, &sibling)?;
            let mut bound = app.clone();
            api::live::seal(&mut bound, plan, &sibling).map_err(std::io::Error::other)?;
            Ok(Some(bound))
        };
        let Some(host) = host else {
            if drawing {
                let signed = updates
                    .zip(release)
                    .map(|(updates, (version, _))| (updates, version));
                drawing::link(root, app, plan, release.is_some(), dir.path(), signed)
                    .map(|others| read = others)
            } else {
                let bound = seal(app)?;
                let app = bound.as_ref().unwrap_or(app);
                providers::link(root, app, plan, release.is_some(), dir.path())
            }
            .map_err(std::io::Error::other)?;
            return Ok(dir);
        };
        fs::copy(&host, dir.path().join("app"))?;
        if let Some(package) = updates {
            package.write(dir.path())?;
            return Ok(dir);
        }
        if let Some(world) = app.world {
            let files = host.with_extension("files");
            for name in world.files() {
                fs::copy(files.join(name), dir.path().join(name)).map_err(|e| {
                    std::io::Error::other(format!("install {} with {name}: {e}", world.runner()))
                })?;
            }
        }
        if let Some(profile) = app.regions {
            fs::write(
                dir.path().join("regions.json"),
                serde_json::to_vec_pretty(&profile.report())?,
            )?;
        }
        let bound = seal(app)?;
        let app = bound.as_ref().unwrap_or(app);
        let bytes = api::encode(app, plan).map_err(std::io::Error::other)?;
        fs::write(dir.path().join("app.exact"), bytes)?;
        Ok(dir)
    })()
    .map_err(|e| format!("{}: {e}", output.display()))?;
    copy_fonts(root, plan, dir.path()).map_err(|e| format!("bundled font: {e}"))?;
    copy_videos(root, plan, dir.path())?;
    let extended_origin = provider == api::Provider::Origin
        && (plan.router.is_some() || api::origin::field_actions(plan));
    let keeps = plan.root_settings_required();
    if signed
        || keeps
        || app.images.photos()
        || app.surfaces.is_some()
        || needs_verification(provider, extended_origin)
        || plan_needs_verification(plan)
    {
        let result = Command::new(dir.path().join("app"))
            .arg("--verify")
            .output()
            .map_err(|e| e.to_string())?;
        if !result.status.success() {
            return Err(format!(
                "presenter verification failed. Check that the Linux presenter matches the CLI. {}",
                String::from_utf8_lossy(&result.stderr).trim()
            ));
        }
    }
    // The presenter links these libraries whether or not this app keeps a secret or has a video.
    let links = |part| {
        let (_, parts) = stage::installed(provider.runner());
        parts.is_some_and(|parts| parts.contains(part))
    };
    let mut library = String::new();
    let queries = api::live::receipt(app).is_some() && !api::live::keeps_secrets(app);
    if queries && links(api::live::SECRETS) {
        library.push_str(", libsecret-1-0");
    }
    if release.is_some() && !linked && !api::videos::used(plan) && links(api::videos::PART) {
        library.push_str(", libgstreamer-plugins-base1.0-0");
    }
    let package = release
        .map(|(version, depends)| {
            let depends = format!("{depends}{library}");
            Ok((debian(dir.path(), app, version, &depends, plan)?, depends))
        })
        .transpose()
        .map_err(|e: std::io::Error| format!("Debian package: {e}"))?;
    Ok(Product {
        read,
        dir,
        package,
        provider,
        keeps,
    })
}

/// Copies the files of the plan's fonts below another folder.
fn copy_fonts(from: &Path, plan: &exact_plan::Plan, to: &Path) -> std::io::Result<()> {
    for face in &plan.faces {
        let source = Path::new(plan.str(face.source));
        let file = to.join(source);
        fs::create_dir_all(file.parent().unwrap_or(to))?;
        fs::write(&file, fs::read(from.join(source))?)?;
    }
    Ok(())
}

/// Copies the files that the plan's videos play below another folder.
fn copy_videos(from: &Path, plan: &exact_plan::Plan, to: &Path) -> Result<(), String> {
    for name in api::videos::files(plan) {
        let file = to.join(&name);
        fs::create_dir_all(file.parent().unwrap_or(to))
            .and_then(|()| fs::copy(from.join(&name), &file))
            .map_err(|e| format!("bundled video {name}: {e}"))?;
    }
    Ok(())
}

fn debian_dependencies(app: &api::App, plan: &exact_plan::Plan, camera: bool) -> String {
    use exact_plan::{BindingKind, Opcode, StrId};
    let mut packages = vec!["libgtk-4-1 (>= 4.14)", "libc6 (>= 2.39)"];
    if exact_module_schema::local::routed_reminders(plan) {
        packages.push("xdg-desktop-portal (>= 1.20)");
    } else if camera || api::providers::reminders(plan) {
        packages.push("xdg-desktop-portal");
    }
    if camera {
        packages.extend([
            "gstreamer1.0-pipewire",
            "gstreamer1.0-plugins-base",
            "gstreamer1.0-plugins-good",
            "gstreamer1.0-plugins-bad",
        ]);
    }
    if api::videos::used(plan) {
        packages.extend([
            "libgstreamer-plugins-base1.0-0",
            "gstreamer1.0-plugins-base",
            "gstreamer1.0-plugins-good",
            "gstreamer1.0-libav",
        ]);
        // It reads the segments of an HLS stream. The camera names it too.
        if api::videos::remote(plan) && !camera {
            packages.push("gstreamer1.0-plugins-bad");
        }
    }
    let world = app.world;
    let secure_source = plan.fetches.iter().any(|request| {
        let origin = plan.str(request.origin);
        origin.starts_with("https://") || origin.starts_with("wss://")
    });
    if app.provider(plan).app_http() || secure_source || api::videos::remote(plan) {
        packages.push("ca-certificates");
    }
    if matches!(app.payload, Some(api::Payload::Account(_))) {
        packages.extend(["libsecret-1-0", "desktop-file-utils", "libglib2.0-bin"]);
    }
    if api::live::keeps_secrets(app) {
        packages.push("libsecret-1-0");
    }
    if api::live::drawing(app).is_some() {
        packages.extend(["libvulkan1", "libgl1"]);
    }
    if api::iframe(plan) {
        packages.extend(["libwebkitgtk-6.0-4", "bubblewrap", "xdg-dbus-proxy"]);
    }
    if world.is_some() || app.surfaces.is_some() {
        packages.push("libvulkan1");
    }
    if world == Some(api::World::PlantLife) {
        packages.push("libasound2t64");
    }
    // GTK reads symbolic theme icons as SVG. A dynamic row can choose one at runtime.
    if plan.bindings.iter().any(|b| {
        b.kind == BindingKind::Prop
            && b.id == exact_schema::PropId::ImageSource as u16
            && exact_core_plan::direct(plan.code(b.expr), Opcode::Str)
                .is_none_or(|id| api::symbol(plan.str(StrId(id))).is_some())
    }) {
        packages.extend(["adwaita-icon-theme", "librsvg2-common"]);
    }
    packages.join(", ")
}

/// What the app can go without: a photo's place stays empty without a decoder, and a search of
/// the network is `unavailable` without Avahi.
fn recommends(images: &api::Images, plan: &exact_plan::Plan) -> String {
    use exact_module_schema::local::{local_network, provider_interface};
    let mut packages = Vec::new();
    if images.photos() {
        packages.extend(["heif-gdk-pixbuf", "libheif-plugin-libde265"]);
    }
    let mut modules = plan.modules.iter();
    if modules.any(|m| provider_interface(plan.str(m.package)) == local_network::PACKAGE_ID) {
        packages.push("avahi-daemon");
    }
    if packages.is_empty() {
        return String::new();
    }
    format!("Recommends: {}\n", packages.join(", "))
}

fn debian(
    dir: &Path,
    app: &api::App,
    version: &str,
    dependencies: &str,
    plan: &exact_plan::Plan,
) -> std::io::Result<PathBuf> {
    let routed = exact_module_schema::local::routed_reminders(plan);
    let temp = tempfile::tempdir_in(dir)?;
    let root = temp.path();
    let id = &app.id;
    let (name, category) = if app.world.is_some() {
        (format!("{} (Linux game trial)", app.name), "Game")
    } else {
        (app.name.clone(), "Utility")
    };
    let control = root.join("DEBIAN");
    let lib = root.join("usr/lib").join(id);
    let menu = root.join("usr/share/applications");
    for path in [&control, &lib, &menu] {
        fs::create_dir_all(path)?
    }
    let resources = app.world.map(api::World::files).unwrap_or_default();
    for file in ["app", "app.exact"].iter().chain(resources) {
        fs::copy(dir.join(file), lib.join(file))?;
    }
    copy_fonts(dir, plan, &lib)?;
    copy_videos(dir, plan, &lib).map_err(std::io::Error::other)?;
    for file in fs::read_dir(dir)? {
        let name = file?.file_name();
        if name.to_string_lossy().starts_with(MODULE) {
            fs::copy(dir.join(&name), lib.join(&name))?;
        }
    }
    if dir.join("evolution.json").is_file() {
        fs::copy(dir.join("evolution.json"), lib.join("evolution.json"))?;
    }
    if api::live::receipt(app).is_some() {
        fs::copy(dir.join(api::live::FILE), lib.join(api::live::FILE))?;
    }
    if app.surfaces.is_some() {
        fs::copy(dir.join(api::surfaces::FILE), lib.join(api::surfaces::FILE))?;
    }
    let (details, comment) = if let Some(profile) = app.regions {
        fs::copy(dir.join("regions.json"), lib.join("regions.json"))?;
        let summary = profile.summary();
        (format!("\n {summary}"), format!("Comment={summary}\n"))
    } else {
        Default::default()
    };
    let recommended = recommends(&app.images, plan);
    fs::write(control.join("control"),format!("Package: {id}\nVersion: {version}\nArchitecture: amd64\nMaintainer: Exact Linux\nDepends: {dependencies}\n{recommended}Description: {name}{details}\n"))?;
    let handler = if routed {
        let services = root.join("usr/share/dbus-1/services");
        fs::create_dir_all(&services)?;
        fs::write(
            services.join(format!("{id}.service")),
            format!("[D-BUS Service]\nName={id}\nExec=/usr/lib/{id}/app --dbus\n"),
        )?;
        "\nDBusActivatable=true".into()
    } else if matches!(app.payload, Some(api::Payload::Account(_))) {
        format!(" %u\nMimeType=x-scheme-handler/{id};")
    } else {
        String::new()
    };
    fs::write(menu.join(format!("{id}.desktop")),format!("[Desktop Entry]\nType=Application\nName={name}\n{comment}Exec=/usr/lib/{id}/app{handler}\nTerminal=false\nCategories={category};\n"))?;
    if api::iframe(plan) {
        app_armor(root, id)?;
    }
    #[cfg(unix)]
    share(
        root,
        &[
            lib.join("app"),
            lib.join(api::live::FILE),
            control.join("postinst"),
        ],
    )?;
    let dest = dir.join(format!("{id}_{version}_amd64.deb"));
    let result = Command::new("dpkg-deb")
        .args(["--build", "--root-owner-group", "-Zgzip", "-z1"])
        .arg(root)
        .arg(&dest)
        .output()?;
    if !result.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&result.stderr).into_owned(),
        ));
    }
    Ok(dest)
}

/// Lets every user read a package that was built under a strict umask.
#[cfg(unix)]
fn share(path: &Path, programs: &[PathBuf]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = path.is_dir();
    let runs = folder || programs.iter().any(|p| p == path);
    let mode = if runs { 0o755 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    if folder {
        for item in fs::read_dir(path)? {
            share(&item?.path(), programs)?;
        }
    }
    Ok(())
}

/// Let the app start the sandbox of WebKitGTK where AppArmor keeps user namespaces from programs
/// without a profile. The profile restricts nothing else (LLP 1231.000 D20).
fn app_armor(root: &Path, id: &str) -> std::io::Result<()> {
    let folder = root.join("etc/apparmor.d");
    fs::create_dir_all(&folder)?;
    let profile = format!(
        "abi <abi/4.0>,\ninclude <tunables/global>\n\nprofile {id} /usr/lib/{id}/app flags=(unconfined) {{\n  userns,\n}}\n"
    );
    fs::write(folder.join(id), profile)?;
    let control = root.join("DEBIAN");
    fs::write(control.join("conffiles"), format!("/etc/apparmor.d/{id}\n"))?;
    let load = control.join("postinst");
    // A system without AppArmor needs no profile, and the app installs where one does not load.
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = configure ] && aa-enabled --quiet 2>/dev/null; then\n  apparmor_parser -r -T -W /etc/apparmor.d/{id} || true\nfi\n"
    );
    fs::write(&load, script)
}

pub(super) fn build(request: &Request) -> Outcome {
    let mut findings = Vec::new();
    match build_inner(request, &mut findings) {
        Ok(mut out) => {
            out.findings.extend(findings);
            out
        }
        Err(error) => Outcome::refused(vec![crate::module_error(
            &request.cwd,
            &error,
            &request.argv,
        )
        .unwrap_or_else(|| build_refusal(&error))]),
    }
}

// Linux admission has already validated each image and bounded its decoded size.
fn refilter_png(data: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;
    let info = reader.info();
    if info.srgb.is_some()
        || info.source_gamma.is_some()
        || info.source_chromaticities.is_some()
        || info.icc_profile.is_some()
        || info.exif_metadata.is_some()
    {
        return None;
    }
    let mut packed = Vec::new();
    let mut output = png::Encoder::new(&mut packed, frame.width, frame.height);
    output.set_color(frame.color_type);
    output.set_compression(png::Compression::High);
    output.set_filter(png::Filter::Sub);
    let mut writer = output.write_header().ok()?;
    if frame.width * frame.height < 64 * 1024 {
        writer.write_image_data(&pixels).ok()?;
    } else {
        // PNG Sub subtracts the same channel of the pixel to the left.
        let stride = frame.color_type.samples();
        let mut rows = Vec::with_capacity(frame.buffer_size() + frame.height as usize);
        for row in pixels[..frame.buffer_size()].chunks_exact(frame.line_size) {
            rows.push(1);
            rows.extend_from_slice(&row[..stride]);
            for (&value, &left) in row[stride..].iter().zip(row) {
                rows.push(value.wrapping_sub(left));
            }
        }
        pixels.resize(data.len(), 0);
        let (body, status) =
            zlib_rs::compress_slice(&mut pixels, &rows, zlib_rs::DeflateConfig::new(8));
        if status != zlib_rs::ReturnCode::Ok {
            return None;
        }
        writer.write_chunk(png::chunk::IDAT, body).ok()?;
    }
    writer.finish().ok()?;
    (packed.len() < data.len()).then_some(packed)
}

fn compact_pngs(images: &mut api::Images) {
    let mut files: Vec<_> = images
        .files
        .iter_mut()
        .filter(|(path, _)| path.to_ascii_lowercase().ends_with(".png"))
        .collect();
    files.sort_unstable_by(|(_, a), (_, b)| (a.len(), a).cmp(&(b.len(), b)));
    let mut groups: Vec<_> = files.chunk_by_mut(|a, b| a.1 == b.1).collect();
    let batch = groups.len().div_ceil(4).max(1);
    std::thread::scope(|scope| {
        for groups in groups.chunks_mut(batch) {
            scope.spawn(move || {
                for group in groups {
                    if let Some(packed) = refilter_png(group[0].1) {
                        for (_, bytes) in group.iter_mut() {
                            bytes.clone_from(&packed);
                        }
                    }
                }
            });
        }
    });
}

/// What the options of a Linux build have wrong by themselves.
pub(super) fn refused_options(r: &Request) -> Option<Outcome> {
    let why = check_options(r).err()?;
    Some(Outcome::refused(vec![build_refusal(&why)]))
}

fn build_refusal(why: &str) -> Diagnostic {
    Diagnostic::new(ids::CHECK_FINDING, format!("Linux build: {why}"))
}

const BUILD_NUMBER: &str =
    "use --release --build-number with an app that reads exactDelivery.buildNumber";

fn check_options(r: &Request) -> Result<(), String> {
    if r.string("profile").unwrap_or("direct") != "direct"
        || r.args.iter().any(|(&k, v)| {
            v.is_some() && !matches!(k, "profile" | "out" | "version" | "build-number")
        })
        || ["allow-unpinned-host-pack", "export-host-pack", "dmg"]
            .iter()
            .any(|key| r.flag(key))
    {
        return Err(
            "Linux accepts direct builds with --out, --plan, --release, --unsigned, --version and --build-number"
                .into(),
        );
    }
    if (!r.flag("release") && r.string("version").is_some()) || !api::delivery::numeric(version(r))
    {
        return Err("use --release --version with a dotted numeric Debian version".into());
    }
    if !r.flag("release") && r.string("build-number").is_some() {
        return Err(BUILD_NUMBER.into());
    }
    Ok(())
}

fn version(r: &Request) -> &str {
    r.string("version").unwrap_or(env!("CARGO_PKG_VERSION"))
}

pub(super) fn platform_refusal() -> Option<Diagnostic> {
    platform().err().map(|why| build_refusal(&why))
}

pub(super) fn release_manifest(root: &Path) -> Option<Diagnostic> {
    (!root.join("app.json").is_file())
        .then(|| build_refusal("set a unique app id in app.json before making a Debian package"))
}

fn build_inner(r: &Request, findings: &mut Vec<Diagnostic>) -> Result<Outcome, String> {
    let release = r.flag("release");
    let version = version(r);
    let build_number = r.string("build-number");
    platform()?;
    let (mut app, plan, mut extras) = compile(
        &r.cwd,
        false,
        release.then_some(api::delivery::Release {
            version,
            build_number,
        }),
    )?;
    let left = app.images.photos.left_out().iter();
    findings.extend(left.map(|why| Diagnostic::new(ids::CHECK_WARNING, why)));
    let updates = &extras.updates;
    let installed = api::delivery::installed(&app);
    if build_number.is_some() && installed.and_then(|id| id.build_number()).is_none() {
        return Err(BUILD_NUMBER.into());
    }
    if release {
        if let Some(error) = release_manifest(&r.cwd) {
            return Ok(Outcome::refused(vec![error]));
        }
    }
    let provider = app.provider(&plan);
    let camera = provider == api::Provider::Providers && providers::camera(&r.cwd, &plan, &app)?;
    let mut depends = debian_dependencies(&app, &plan, camera);
    if provider == api::Provider::Providers && providers::uniform(&r.cwd)? {
        depends.push_str(", libvulkan1, mesa-vulkan-drivers | vulkan-icd");
    }
    if updates.is_some() && !depends.contains("ca-certificates") {
        depends.push_str(", ca-certificates");
    }
    let mut result = json!({
        "target": "linux",
        "release": release,
        "profile": "direct",
        "build_mode": if matches!(provider, api::Provider::Providers|api::Provider::DrawingActivities) || app.surfaces.is_some() {"local-cargo"} else {"local-stamp"},
        "signed": false,
        "permits_native_code_ota": false,
        "privacy_manifest": null,
        "symbol_archive": null,
        "host": {"runner": provider.runner(), "protocol": provider.protocol(), "debian_depends": depends}
    });
    if let Some((roles, page)) = api::live::drawing(&app) {
        result["host"]["drawing"] = json!({
            "drawers": roles.drawers,
            "projector": roles.projector,
            "artwork": roles.artwork,
            "bundled_page": page,
            "registration": if r.flag("plan") { "declared" } else { "verified" },
        });
    }
    if let Some(package) = updates {
        if provider != api::Provider::DrawingActivities {
            result["host"]["runner"] = json!(api::Provider::Live.runner());
            result["host"]["protocol"] = json!(api::delivery::package::protocol());
        } else if package.content().is_some() {
            result["build_mode"] = json!("content");
        }
        result["host"]["updates"] = package.report();
    }
    if let Some(lock) = api::live::receipt(&app).and_then(|r| r.app_lock.as_ref()) {
        result["host"]["app_lock"] = json!(lock);
    }
    if let Some(identity) = installed {
        result["host"]["delivery"] = json!(identity);
    }
    let notice = if let Some(api::Payload::Account(account)) = &app.payload {
        let auth = &account.auth;
        let (callback, requires) = match auth.grant {
            api::account::Grant::Code => (Some(&auth.callback_uri), "Install the matching Debian package and select its handler for browser sign-in. Development and portable builds keep separate accounts."),
            api::account::Grant::Password => (None, "The app asks for the user name and password. Development and portable builds keep separate accounts."),
        };
        result["account"] = json!({"callback": callback, "requires": requires});
        Some(requires)
    } else if provider.has_activities() {
        result["activities"] = api::activity::report(&app);
        Some(api::activity::summary(&app))
    } else if let Some(profile) = app.regions {
        result["regions"] = profile.report();
        Some(profile.summary())
    } else if let Some(world) = app.world {
        let trial = "Linux game trial. Full HD missed frame and input budgets. Physical displays and a second GPU remain unqualified.";
        result["game"] = json!({"status":"trial","name":world.descriptor().world, "qualification":trial, "requires":"Vulkan"});
        Some(trial)
    } else {
        None
    };
    if r.flag("plan") {
        let text = notice.unwrap_or("Linux x86-64 plan admitted");
        return Ok(Outcome::new(result, text));
    }
    let output = r.string("out").unwrap_or("target/exact-linux/build");
    let dir = r.cwd.join(output);
    if provider == api::Provider::DrawingActivities {
        if let Some((package, bytes)) = updates
            .as_ref()
            .and_then(|u| u.content().map(|bytes| (u, bytes)))
        {
            let write = || -> std::io::Result<_> {
                fs::create_dir_all(&dir)?;
                let folder = tempfile::Builder::new()
                    .prefix("content-")
                    .tempdir_in(&dir)?;
                fs::write(folder.path().join("app.exact"), bytes)?;
                if package.live() {
                    fs::write(
                        folder.path().join("evolution.json"),
                        api::delivery::package::EVOLUTION,
                    )?;
                }
                Ok(folder.keep())
            };
            let bundle = write().map_err(|e| format!("{}: {e}", dir.display()))?;
            let path = bundle.join("app.exact");
            result["bundle"] = json!(bundle);
            result["product_path"] = json!(path);
            return Ok(Outcome::new(
                result,
                format!("Sign {} for the installed Linux target.", path.display()),
            ));
        }
    }
    if release && updates.is_none() {
        compact_pngs(&mut app.images);
    }
    let product = stamp(
        &r.cwd,
        &dir,
        &app,
        &plan,
        release.then_some((version, depends.as_str())),
        &mut extras,
    )?;
    if let Some(package) = &extras.updates {
        result["host"]["updates"] = package.report();
    }
    let executable = product.executable();
    let mut text = format!("Run {}", executable.display());
    if let Some(message) = notice {
        text.push_str(&format!("\n{message}"));
    }
    if let Some((package, depends)) = product.package {
        result["host"]["debian_depends"] = json!(depends);
        text.push_str(&format!("\nInstall {}", package.display()));
        result["debian_package"] = json!(package);
    }
    result["bundle"] = json!(product.dir.keep());
    result["product_path"] = json!(executable);
    Ok(Outcome::new(result, text))
}

pub(super) fn dev(r: &Request) -> Outcome {
    match develop(r) {
        Ok((n, path)) => Outcome::new(
            json!({"host":"linux","url":null,"rebuilds":n,"simulator":null,"interactive":false,"product_path":path}),
            path.map_or_else(
                || format!("Linux dev completed {n} build(s)"),
                |p| format!("Run {}", p.display()),
            ),
        ),
        Err(e) => Outcome::refused(vec![crate::module_error(&r.cwd, &e, &r.argv)
            .unwrap_or_else(|| Diagnostic::new(ids::DEV_REFUSED, e))]),
    }
}

fn develop(r: &Request) -> Result<(u64, Option<PathBuf>), String> {
    if r.flag("lan") {
        return Err(
            "Linux dev has no web server. Run `exact dev --lan` to share the web preview.".into(),
        );
    }
    if r.flag("pick") || r.string("sim").is_some() || r.integer("port").is_some() {
        return Err("Linux dev takes no simulator, picker or port".into());
    }
    platform()?;
    let root = &r.cwd;
    let build = || {
        let (app, plan, mut extras) = compile(root, true, None)?;
        for why in app.images.photos.left_out() {
            eprintln!("exact dev (linux): {why}");
        }
        stamp(
            root,
            &root.join("target/exact-linux/dev"),
            &app,
            &plan,
            None,
            &mut extras,
        )
    };
    let inputs = watch(root);
    let current = build()?;
    if r.flag("once") {
        return Ok((1, Some(current.dir.keep().join("app"))));
    }
    Ok((stage::develop(root, "Linux", inputs, current, build)?, None))
}

/// The files whose edits build the app again.
fn watch(root: &Path) -> InputWatch {
    let mut inputs = InputWatch::new(root);
    inputs.watch_typescript();
    inputs.watch_data(super::providers::query_files);
    inputs
}

impl stage::Product for Product {
    fn read(&self) -> BTreeSet<PathBuf> {
        self.read.clone()
    }

    fn launch(&self, root: &Path) -> Result<Child, String> {
        let mut command = Command::new(self.executable());
        if self.provider.base() == api::Provider::Documents {
            command.current_dir(root);
        }
        if self.provider == api::Provider::Regions {
            command.env("XDG_DATA_HOME", self.dir.path().join("dev-data"));
        }
        let world = matches!(self.provider, api::Provider::World(_));
        let limit = Duration::from_secs(if world { 40 } else { 15 });
        stage::launch(command.arg("--dev"), limit, "Linux")
    }

    fn overlaps(&self) -> bool {
        can_prelaunch(self.provider) && !self.keeps
    }

    fn held(&self) -> Option<&'static str> {
        (self.provider.base() == api::Provider::Documents).then_some("Document windows remain open to preserve drafts. Close them and run exact dev linux to load this build.")
    }
}
