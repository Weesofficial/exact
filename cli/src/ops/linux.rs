//! Linux builds stamp a host or link the app's providers (LLP 1231.000).
mod drawing;
mod live;
mod providers;
#[cfg(test)]
mod tests;
mod updates;
use super::{dev::watch::InputWatch, stage};
use exact_diag::{ids, Diagnostic};
use exact_js_ts_build::{calls, PublicEnv};
use exact_linux_api as api;
use exact_op::{Outcome, Request};
use exact_toolchain_api::{plan_host_target, HostEnvironment, ReleasePlatform, Target, TARGET};
use serde_json::json;
use std::{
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

pub(super) fn probe(provider: api::Provider) -> Result<PathBuf, String> {
    probe_runner(provider.runner(), &provider.protocol())
}

fn probe_runner(runner: &str, protocol: &str) -> Result<PathBuf, String> {
    let (path, answer) = stage::installed(runner);
    if answer.as_deref() == Some(protocol) {
        return Ok(path);
    }
    Err(format!(
        "install the matching Linux toolchain and GTK 4 for {}",
        path.display()
    ))
}

struct Product {
    dir: tempfile::TempDir,
    package: Option<PathBuf>,
    provider: api::Provider,
}
impl Product {
    fn executable(&self) -> PathBuf {
        self.dir.path().join("app")
    }
}

pub(super) fn collection(
    map: &contract::SourceMap,
    bytes: Vec<u8>,
    plan: &exact_plan::collection::CollectionPlan,
    dev: bool,
    release: bool,
) -> Result<(api::App, exact_plan::Plan), String> {
    let root = map.compiled_app_root();
    if api::providers::reminders(plan.plan()) {
        return Err("On Linux, use scheduleLocal in a standalone app without collections.".into());
    }
    if drawing::setting(root)?.is_some() {
        return Err("Linux drawings need an ordinary Contract app.".into());
    }
    if updates::setting(root)?.is_some() {
        return Err("Linux updates do not support collections.".into());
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
    if plan.account_partition().is_none() {
        if !script {
            return api::origin::describe(root, bytes, dev);
        }
        if !contract::kept_secret_names(root).is_empty() {
            return Err("Use app.ts without secrets in a Linux device collection.".into());
        }
        let module = compile_script(map, plan.plan(), &[], release)?;
        return api::origin::describe_script(root, bytes, dev, module);
    }
    let auth = contract::Manifest::read(root)?
        .auth()?
        .ok_or("A Linux account partition needs an oauth2-pkce auth block in app.json")?;
    let kept = contract::kept_secret_names(root);
    if auth.user_info_endpoint.is_some()
        || root.join("app.ibc").exists()
        || kept.iter().any(|s| *s != auth.secret)
    {
        return Err("Use only the declared sign-in secret and omit auth.userInfoEndpoint and bundled bytecode in a Linux account collection.".into());
    }
    let config = api::account::AuthConfig {
        issuer: auth.issuer,
        authorization_endpoint: auth.authorization_endpoint,
        token_endpoint: auth.token_endpoint,
        client_id: auth.client_id,
        scopes: auth.scopes,
        callback_uri: auth.callback,
        access_secret: auth.secret,
    };
    let module = script
        .then(|| compile_script(map, plan.plan(), &[], release))
        .transpose()?;
    api::account::prepare(root, bytes, config, dev, module)
}

pub(super) fn select_scroll_views(map: &contract::SourceMap, plan: &mut exact_plan::Plan) {
    map.select_scroll_views(plan, |p| check(map, p).err());
}

pub(super) fn check(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
) -> Result<api::App, String> {
    if let Some(setting) = updates::setting(map.compiled_app_root())? {
        return setting.prepare(map, plan, None).map(|(app, _)| app);
    }
    ordinary(map, plan, false, None).map(|(app, _)| app)
}

fn ordinary(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, Option<exact_plan::Plan>), String> {
    use exact_static_web::rust_snapshot;
    let root = map.compiled_app_root();
    let package = rust_snapshot::package(root).map_err(|e| e.detail)?;
    let drawing = drawing::setting(root)?;
    if api::providers::reminders(plan) {
        if drawing.is_some() {
            return Err(
                "To use scheduleLocal on Linux, omit host.linux.drawing from app.json.".into(),
            );
        }
        if package.is_some() || root.join("app.ts").exists() || root.join("app.ibc").exists() {
            return Err("Use scheduleLocal without an app worker on Linux. Omit app.ts, app.ibc and rust.module.package.".into());
        }
    }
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
    {
        if package.is_some() {
            return Err("Linux module calls cannot be combined with a Rust query worker".into());
        }
        return Ok((providers::describe(root, plan, dev)?, None));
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
    let bytes = compile_script(map, plan, native, release.is_some())?;
    Ok((api::script::prepared(root, plan, dev, bytes, store)?, None))
}

pub(super) fn compile_script(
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
    calls::compile(
        map.compiled_app_root(),
        &declarations,
        &sources,
        release,
        &env,
    )
}

fn compile(
    root: &Path,
    dev: bool,
    release: Option<api::delivery::Release<'_>>,
) -> Result<(api::App, exact_plan::Plan, Option<updates::Package>), String> {
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&root.join("app.contract"), "linux")
        .map_err(|errors| contract::format_compile_errors(&errors))?;
    match compiled {
        contract::PortCompiled::Ordinary(mut plan, map) => {
            select_scroll_views(&map, &mut plan);
            if let Some(setting) = updates::setting(root)? {
                if release.is_none() {
                    return Err("Use exact build linux --release for an update-enabled app. Use a test channel for rehearsal.".into());
                }
                let (app, package) = setting.prepare(&map, &plan, release)?;
                return Ok((app, plan, Some(package)));
            }
            let (app, folded) = ordinary(&map, &plan, dev, release)?;
            Ok((app, folded.unwrap_or(plan), None))
        }
        contract::PortCompiled::Collection(c) => {
            collection(&c.map, c.envelope, &c.plan, dev, release.is_some())
                .map(|(app, plan)| (app, plan, None))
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
        || matches!(provider, OriginCommands | OriginScript)
        || (provider == Origin && extended_origin)
}

fn stamp(
    root: &Path,
    output: &Path,
    app: &api::App,
    plan: &exact_plan::Plan,
    release: Option<(&str, &str)>,
    updates: Option<&mut updates::Package>,
) -> Result<Product, String> {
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
        (!linked).then(|| probe(provider)).transpose()?
    };
    let worker = if drawing {
        None
    } else {
        live::build(root, app)?
    };
    let dir = (|| -> std::io::Result<_> {
        fs::create_dir_all(output)?;
        let dir = tempfile::Builder::new().prefix("app-").tempdir_in(output)?;
        let Some(host) = host else {
            if drawing {
                let signed = updates
                    .zip(release)
                    .map(|(updates, (version, _))| (updates, version));
                drawing::link(root, app, plan, release.is_some(), dir.path(), signed)
            } else {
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
        let mut bound;
        let app = if let Some(worker) = worker {
            let sibling = dir.path().join(api::live::FILE);
            fs::copy(worker, &sibling)?;
            bound = app.clone();
            api::live::seal(&mut bound, plan, &sibling).map_err(std::io::Error::other)?;
            &bound
        } else {
            app
        };
        let bytes = api::encode(app, plan).map_err(std::io::Error::other)?;
        fs::write(dir.path().join("app.exact"), bytes)?;
        Ok(dir)
    })()
    .map_err(|e| format!("{}: {e}", output.display()))?;
    let extended_origin = provider == api::Provider::Origin
        && (plan.router.is_some() || api::origin::field_actions(plan));
    if signed || needs_verification(provider, extended_origin) || api::field_groups(plan) {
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
    let package = release
        .map(|(version, depends)| debian(dir.path(), app, version, depends))
        .transpose()
        .map_err(|e| format!("Debian package: {e}"))?;
    Ok(Product {
        dir,
        package,
        provider,
    })
}

fn debian_dependencies(app: &api::App, plan: &exact_plan::Plan, camera: bool) -> String {
    use exact_plan::{BindingKind, Opcode, StrId};
    let mut packages = vec!["libgtk-4-1 (>= 4.14)", "libc6 (>= 2.39)"];
    if camera || api::providers::reminders(plan) {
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
    let world = app.world;
    if app.provider(plan).base() == api::Provider::Account {
        packages.extend(["libsecret-1-0", "desktop-file-utils", "libglib2.0-bin"]);
    }
    if let Some((_, page)) = api::live::drawing(app) {
        packages.extend(["libvulkan1", "libgl1"]);
        if page {
            packages.extend(["libwebkitgtk-6.0-4", "bubblewrap", "xdg-dbus-proxy"]);
        }
    }
    if world.is_some() {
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

fn debian(
    dir: &Path,
    app: &api::App,
    version: &str,
    dependencies: &str,
) -> std::io::Result<PathBuf> {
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
    if dir.join("evolution.json").is_file() {
        fs::copy(dir.join("evolution.json"), lib.join("evolution.json"))?;
    }
    if api::live::receipt(app).is_some() {
        fs::copy(dir.join(api::live::FILE), lib.join(api::live::FILE))?;
    }
    let (details, comment) = if let Some(profile) = app.regions {
        fs::copy(dir.join("regions.json"), lib.join("regions.json"))?;
        let summary = profile.summary();
        (format!("\n {summary}"), format!("Comment={summary}\n"))
    } else {
        Default::default()
    };
    fs::write(control.join("control"),format!("Package: {id}\nVersion: {version}\nArchitecture: amd64\nMaintainer: Exact Linux\nDepends: {dependencies}\nDescription: {name}{details}\n"))?;
    let handler = if matches!(app.payload, Some(api::Payload::Account(_))) {
        format!(" %u\nMimeType=x-scheme-handler/{id};")
    } else {
        String::new()
    };
    fs::write(menu.join(format!("{id}.desktop")),format!("[Desktop Entry]\nType=Application\nName={name}\n{comment}Exec=/usr/lib/{id}/app{handler}\nTerminal=false\nCategories={category};\n"))?;
    #[cfg(unix)]
    if !handler.is_empty() {
        use std::os::unix::fs::PermissionsExt;
        for (item, mode) in [
            (lib.clone(), 0o755),
            (lib.join("app"), 0o755),
            (lib.join("app.exact"), 0o644),
            (menu.join(format!("{id}.desktop")), 0o644),
        ] {
            fs::set_permissions(item, fs::Permissions::from_mode(mode))?;
        }
    }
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

pub(super) fn build(request: &Request) -> Outcome {
    match build_inner(request) {
        Ok(out) => out,
        Err(error) => Outcome::refused(vec![Diagnostic::new(
            ids::CHECK_FINDING,
            format!("Linux build: {error}"),
        )]),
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
        .filter(|(path, _)| path.ends_with(".png"))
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

fn build_inner(r: &Request) -> Result<Outcome, String> {
    let release = r.flag("release");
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
    let version = r.string("version").unwrap_or(env!("CARGO_PKG_VERSION"));
    if (!release && r.string("version").is_some()) || !api::delivery::numeric(version) {
        return Err("use --release --version with a dotted numeric Debian version".into());
    }
    let build_number = r.string("build-number");
    platform()?;
    let (mut app, plan, mut updates) = compile(
        &r.cwd,
        false,
        release.then_some(api::delivery::Release {
            version,
            build_number,
        }),
    )?;
    let installed = api::delivery::installed(&app);
    if build_number.is_some() && (!release || installed.and_then(|id| id.build_number()).is_none())
    {
        return Err(
            "use --release --build-number with an app that reads exactDelivery.buildNumber".into(),
        );
    }
    if release && !r.cwd.join("app.json").is_file() {
        return Err("set a unique app id in app.json before making a Debian package".into());
    }
    let provider = app.provider(&plan);
    let camera = provider == api::Provider::Providers && providers::camera(&r.cwd, &plan, &app)?;
    let mut depends = debian_dependencies(&app, &plan, camera);
    if updates.is_some() {
        depends.push_str(", ca-certificates");
    }
    let mut result = json!({
        "target": "linux",
        "release": release,
        "profile": "direct",
        "build_mode": if matches!(provider, api::Provider::Providers|api::Provider::DrawingActivities) {"local-cargo"} else {"local-stamp"},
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
    if let Some(package) = &updates {
        if provider != api::Provider::DrawingActivities {
            result["host"]["runner"] = json!(api::Provider::Live.runner());
            result["host"]["protocol"] = json!(api::delivery::package::protocol());
        } else if package.content().is_some() {
            result["build_mode"] = json!("content");
        }
        result["host"]["updates"] = package.report();
    }
    if let Some(identity) = installed {
        result["host"]["delivery"] = json!(identity);
    }
    let notice = if provider.base() == api::Provider::Account {
        let requires = "Install the matching Debian package and select its handler for browser sign-in. Development and portable builds keep separate accounts.";
        let callback = &api::account::get(&app)?.auth.callback_uri;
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
        updates.as_mut(),
    )?;
    if let Some(package) = &updates {
        result["host"]["updates"] = package.report();
    }
    let executable = product.executable();
    let mut text = format!("Run {}", executable.display());
    if let Some(message) = notice {
        text.push_str(&format!("\n{message}"));
    }
    if let Some(package) = product.package {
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
        Err(e) => Outcome::refused(vec![Diagnostic::new(ids::DEV_REFUSED, e)]),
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
        let (app, plan, mut updates) = compile(root, true, None)?;
        stamp(
            root,
            &root.join("target/exact-linux/dev"),
            &app,
            &plan,
            None,
            updates.as_mut(),
        )
    };
    let mut inputs = InputWatch::new(root);
    inputs.watch_typescript();
    let current = build()?;
    if r.flag("once") {
        return Ok((1, Some(current.dir.keep().join("app"))));
    }
    Ok((stage::develop(root, "Linux", inputs, current, build)?, None))
}

impl stage::Product for Product {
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
        can_prelaunch(self.provider)
    }

    fn held(&self) -> Option<&'static str> {
        (self.provider.base() == api::Provider::Documents).then_some("Document windows remain open to preserve drafts. Close them and run exact dev linux to load this build.")
    }
}
