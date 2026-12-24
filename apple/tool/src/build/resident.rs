//! Stamp one cached host from a private copy of the app.
use super::*;
use exact_apple_stamp::classify::{self, ClassifyRequest, DevelopmentHost, Target};
use publication::Output;
pub use publication::Publication;

#[derive(Debug)]
pub struct InteractivePreview {
    pub omits_split: bool,
}

pub struct Resident;
impl Resident {
    pub fn app_sources(bytes: &[u8]) -> Result<Vec<String>> {
        crate::selection::app_sources(bytes)
    }
    pub fn check(session: &str, app: &Path) -> Result<()> {
        Self::source_plan(session, app).map(drop)
    }
    pub(super) fn validate(session: &str, app: &Path) -> Result<()> {
        let valid = session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        reject_if!(session.is_empty() || session.len() > 40 || !valid =>
            "session id needs 1..40 ASCII letters, digits or hyphens".into());
        fs::metadata(app.join("app.contract"))?;
        Ok(())
    }
    pub fn preflight(session: &str, app: &Path) -> Result<Option<PathBuf>> {
        Self::preflight_plan(session, app).map(|(_, worker)| worker)
    }
    /// The interactive simulator host has neither a socket client to answer requests
    /// nor a network transport (LLP 1199 D3).
    pub fn preflight_interactive(session: &str, app: &Path) -> Result<InteractivePreview> {
        let (plan, worker) = Self::preflight_plan(session, app)?;
        reject_if!(worker.is_some() =>
            Failure::environment("interactive iOS mode does not yet host app-source carriers; run `exact open ios /` for a deterministic carrier session"));
        if let Some(fetch) = plan.fetches.iter().next() {
            let name = plan.str(plan.source(fetch.source).name);
            return Err(Failure::environment(format!(
                "The interactive iOS simulator host cannot send requests for HTTP source `{name}`. Build a standalone app with `exact-apple-tool build simulator --app ./app.contract development`."
            )));
        }
        // The template fixes the window hooks before the app is stamped (LLP 1212.000 D2).
        Ok(InteractivePreview {
            omits_split: !plan.route_splits.is_empty(),
        })
    }
    fn source_plan(
        session: &str,
        app: &Path,
    ) -> Result<(contract::Manifest, exact_plan::Plan, contract::SourceMap)> {
        Self::validate(session, app)?;
        let manifest = admit_manifest(app)?;
        let id = &manifest.id;
        reject_if!(!id.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) =>
            "open ios: invalid app.id; repair ASCII labels in app.json".into());
        let (plan, map) = origin::compile(
            &app.join("app.contract"),
            origin::Target::Resident,
            |errors| contract::format_compile_errors(&errors).into(),
        )?;
        check_swift(app, &manifest, &plan)?;
        Ok((manifest, plan, map))
    }
    fn preflight_plan(session: &str, app: &Path) -> Result<(exact_plan::Plan, Option<PathBuf>)> {
        let (manifest, plan, map) = Self::source_plan(session, app)?;
        let id = manifest.id;
        haptics::Patterns::for_plan(app, &manifest.json, &plan)?;
        let mut admission = Admission::default();
        let canvas = crate::selection::resident_canvas(&plan, app, None)?;
        inspect(&plan, &map, app, canvas, &mut admission);
        let names = Self::app_sources(&plan.encode())?;
        let worker = if names.is_empty() {
            None
        } else {
            crate::raise_open_file_limit();
            match exact_engine_carrier::built(app) {
                Ok(worker) => Some(worker),
                Err(error) => {
                    let message = format!(
                        "open ios {id}: app sources {} need a data carrier. {error}",
                        names.join(", ")
                    );
                    admission.push(message.clone().into(), message);
                    None
                }
            }
        };
        admission.finish()?;
        Ok((plan, worker))
    }
    pub fn launch(session: &str, out: &Path, app: &Path) -> Result<Publication> {
        Self::launch_with(session, out, app, |_| Ok(()))
    }
    pub fn launch_with(
        session: &str,
        out: &Path,
        app: &Path,
        stage: impl FnMut(&str) -> Result<()>,
    ) -> Result<Publication> {
        Self::validate(session, app)?;
        let output = Output::claim(out)?;
        let source = out.join("source/app.contract");
        if source.parent().unwrap().exists() {
            fs::remove_dir_all(source.parent().unwrap())?;
        }
        copy(app, source.parent().unwrap())?;
        prebuilt::stamp_with(session, || Ok(output), &source, app, stage, None)
    }
}
pub(super) fn copy(from: &Path, to: &Path) -> Result<()> {
    copy_dir(from, to, true)
}

pub(super) fn copy_dir(from: &Path, to: &Path, skip_exact: bool) -> Result<()> {
    let canonical_from = fs::canonicalize(from)?;
    let resolved_to = resolve_path(to)?;
    if let Ok(rel) = resolved_to.strip_prefix(&canonical_from) {
        let under_exact = skip_exact
            && rel
                .components()
                .next()
                .is_some_and(|component| component.as_os_str() == ".exact");
        reject_if!(!under_exact =>
            "cannot copy a directory into itself; choose an output directory outside the source");
    }
    copy_entries(from, to, skip_exact)
}

fn resolve_path(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::Prefix(prefix) => resolved.push(prefix.as_os_str()),
            std::path::Component::RootDir => resolved.push(component.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if resolved.exists() {
                    resolved = fs::canonicalize(&resolved)?;
                }
                resolved.pop();
            }
            std::path::Component::Normal(part) => {
                resolved.push(part);
                if resolved.exists() {
                    resolved = fs::canonicalize(&resolved)?;
                }
            }
        }
    }
    Ok(resolved)
}

fn copy_entries(from: &Path, to: &Path, skip_exact: bool) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        if skip_exact && name == ".exact" {
            continue;
        }
        let path = entry.path();
        let target = to.join(&name);
        if file_type.is_dir() {
            copy_entries(&path, &target, skip_exact)?;
        } else if file_type.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

pub(super) fn admit_manifest(app: &Path) -> Result<contract::Manifest> {
    use exact_apple_stamp::{
        host_manifest::HostPackManifest, plist::associated_domains, SdkTarget,
    };

    let manifest = contract::Manifest::read(app)?;
    reject_if!(exact_module_schema::local::requests_background_audio(&manifest.json) =>
        "The resident host cannot provide audio in host.ios.backgroundModes. Build a standalone app with a local/ audio provider or remove the mode.".into());
    reject_if!(manifest.json.get("share_target").is_some() =>
        Failure::check("The resident host cannot embed share_target. Run `exact build ios --sdk simulator` for a standalone app."));
    return_if!(associated_domains(&manifest).next().is_none() => Ok(manifest));
    let sdk = SdkTarget::Simulator;
    let plan = classify::classify(&ClassifyRequest {
        app_dir: app,
        sdk,
        overrides: Default::default(),
        host_target: Target::MacArm64,
        host_env: Default::default(),
        development_host: Some(DevelopmentHost {
            manifest: &HostPackManifest::default_for(sdk),
            part_pin: None,
        }),
    })
    .map_err(|e| Failure::finding(e.message, &["exact", "check", "ios"]))?;
    let command: &[&str] = if plan.module_link {
        &["exact", "build", "ios", "--sdk", "simulator"]
    } else {
        &[
            "exact-apple-tool",
            "build",
            "simulator",
            "--app",
            "./app.contract",
            "development",
            "core",
        ]
    };
    Err(Failure::finding(
        format!(
            "The resident host cannot embed host.ios.associatedDomains. On macOS with Xcode, run `{}` from the app directory.",
            command.join(" ")
        ),
        command,
    ))
}

pub(super) fn check_swift(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
) -> Result<()> {
    use exact_apple_stamp::plist::{bundle_id_override, sanitize_bundle_stem};
    let packages = plan.package_extensions();
    if packages.values().any(|id| id.starts_with("local/")) {
        let selected = native_views::local::ios(plan, app)?;
        if let Some(provider) = selected.first_ios_provider(app) {
            return Err(Failure::ResidentSwift {
                provider,
                bundle: format!("{}.app", sanitize_bundle_stem(&manifest.name)),
                identifier: bundle_id_override(manifest)
                    .unwrap_or(&manifest.id)
                    .to_owned(),
            });
        }
    }
    let unused = classify::unused_local_packages(app, manifest, &packages);
    reject_loose_swift(app, app, unused)
}

// Swift outside a declared package still requires a native extension.
fn reject_loose_swift(app: &Path, directory: &Path, unused: bool) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("app input is not UTF-8")?;
        if name.starts_with('.') || ["target", "node_modules"].contains(&name) {
            continue;
        }
        if path.is_symlink() || (unused && directory == app && name == "modules") {
            continue;
        }
        if path.is_dir() {
            reject_loose_swift(app, &path, unused)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("swift") {
            return Err(format!("prebuilt iOS development host cannot load app-owned Swift `{}`; supply a native development extension or remove that input", path.strip_prefix(app).map_err(|e| e.to_string())?.display()).into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Admission(Vec<(Failure, exact_diag::Diagnostic)>);

impl Admission {
    fn push(&mut self, original: Failure, located: String) {
        self.0.push((
            original,
            crate::failure::check_failed(located, &["exact", "open", "ios", "/"]),
        ));
    }

    fn finish(mut self) -> Result<()> {
        match self.0.len() {
            0 => Ok(()),
            1 => Err(self.0.pop().unwrap().0),
            _ => Err(Failure::Admission(
                self.0.into_iter().map(|(_, record)| record).collect(),
            )),
        }
    }
}

/// Run every plan admission check before selecting or linking a resident host.
pub(super) fn admit(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    source_app: &Path,
    data_app: &Path,
    worker_target: Option<&Path>,
) -> Result<(crate::selection::CanvasSelection, Vec<u8>)> {
    let mut admission = Admission::default();
    let canvas = crate::selection::resident_canvas(plan, data_app, worker_target)?;
    let qualified = inspect(plan, map, source_app, canvas, &mut admission);
    admission.finish()?;
    Ok(qualified)
}

fn inspect(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    source_app: &Path,
    mut canvas: crate::selection::CanvasSelection,
    admission: &mut Admission,
) -> (crate::selection::CanvasSelection, Vec<u8>) {
    let located = |node, finding: &str| {
        let message = finding.replace('\n', " ");
        if let Some((file, (start, _))) = map.node(node) {
            let file = file.strip_prefix(source_app).unwrap_or(file);
            format!("{}:{}:{}: {message}", file.display(), start.line, start.col)
        } else {
            message
        }
    };
    if let Err(error) = crate::admit::product_menus(plan) {
        let message = error.to_string();
        admission.push(error, message);
    }
    for refusal in crate::selection::kind_refusals(plan, true) {
        let message = refusal.message();
        for node in refusal.nodes {
            let error = Failure::finding(&message, &["exact", "check", "ios"]);
            admission.push(error, located(node.0 as usize, &message));
        }
    }
    let checks = [
        sharing::command_refusal(plan, !canvas.drawers.is_empty(), false),
        classify::unlinked_list_placement(plan),
        classify::unlinked_wakelock(plan),
        classify::unlinked_audio(plan),
        classify::unlinked_video_policy(plan),
        classify::unlinked_orientationlock(plan),
        classify::unlinked_delivery(plan),
        classify::unlinked_split_reader(plan),
    ];
    for (_, message) in checks.into_iter().flatten() {
        admission.push(message.into(), message.into());
    }
    if swift_hooks::needs_gesture_bridge(plan) {
        let message = "Gesture programs, drag handles and reorder lists require a per-app iOS gesture bridge. Build a standalone app with `exact-apple-tool build simulator core --app <path/to/app.contract>`.";
        admission.push(
            Failure::finding(message, &["exact", "open", "ios", "/"]),
            message.into(),
        );
    }
    let styles =
        crate::selection::style_refusals_for_product(plan, false, !canvas.drawers.is_empty());
    for (node, name) in styles {
        let original = format!(
            "UIKit cannot present {:?}; remove those styles or add their scene and applier translation",
            [(node, name)]
        );
        let message = format!(
            "UIKit cannot present {name} on plan node {node}; remove the style or add its scene and applier translation"
        );
        admission.push(original.into(), located(node as usize, &message));
    }
    let canvas_original = canvas.single_refusal.take();
    for (node, message) in std::mem::take(&mut canvas.refusals) {
        let original = Failure::finding(
            canvas_original.as_deref().unwrap_or(&message),
            &["exact", "open", "ios", "/"],
        );
        admission.push(original, located(node, &message));
    }
    if !canvas.drawers.is_empty() {
        for (node, row) in plan.nodes.iter().enumerate() {
            if row.node_type == exact_schema::NodeType::Svg as u8 {
                let message = crate::admit::CANVAS_SVG;
                admission.push(
                    message.into(),
                    located(node, &format!("{message} (plan node {node})")),
                );
            }
        }
        for message in crate::admit::canvas_hosts(plan, true) {
            admission.push(message.clone().into(), message);
        }
    }
    let vector = exact_apple_stamp::vectors::bake(plan).unwrap_or_else(|error| {
        let message = format!("SVG bake refused: {error}");
        admission.push(error.into(), message);
        Vec::new()
    });
    (canvas, vector)
}

#[cfg(test)]
#[path = "resident_tests.rs"]
mod tests;
