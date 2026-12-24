//! One simulator resident executable; app inputs are stamped after the cache lookup.
use super::*;
use canvas::Configuration;
use exact_session_host::{BuildInput, BuildPublication, BuildRecord, BuildStatus, BuildStep};
use publication::{Output, Publication};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::time::Instant;

include!("../../../link_table.rs");

/// Every row, reading accessibility through scene receipts; a host that may open a list
/// (`lists`) pairs its rows, and one that cannot links no list row.
pub(super) fn links(lists: bool) -> (String, String) {
    macro_rules! emit {
        ($($name:ident => $field:ident [$catalogue:ident $($selection:tt)*]),*) => {{
            let mut header = "void *exact_links_create(void);\nvoid *exact_links_create_deferred(void);\n".to_string();
            let mut swift = "import UIKit\nfunc appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer {\n let links = (openAtCreation ? exact_links_create() : exact_links_create_deferred())!\n".to_string();
            crate::selection::link_border_grid(&mut header, &mut swift);
            $(if lists || !matches!(stringify!($name), "lists" | "list_seek") {
                header += concat!("void exact_links_", stringify!($name), "(void *);\n");
                swift += concat!(" exact_links_", stringify!($name), "(links)\n");
            })*
            let publisher = if lists { "row_pairs" } else { "receipts" };
            header += &format!("void exact_links_accessibility_{publisher}(void *);\n");
            swift += &format!(" exact_links_accessibility_{publisher}(links)\n");
            swift += " return links\n}\n";
            (header, swift)
        }};
    }
    apple_links!(emit)
}

/// The registry source and whether it links the router. A resident host opens plans it has
/// not seen, so it calls every row; a product calls the rows its plan requires. A Canvas
/// product whose alert can become inert keeps every row, because the dialog host retires an
/// inert alert only where the navigation adapter is compiled; it links the list rows and the
/// row-pair publisher only where its plan has a list (`lists`).
pub(super) fn registry(
    every_row: bool,
    lists: bool,
    bytes: &[u8],
) -> Result<((String, String), bool)> {
    if every_row {
        Ok((links(lists), true))
    } else {
        crate::selection::swift_registry(bytes)
    }
}

pub(super) use exact_apple_stamp::host_manifest::sha256_hex as digest;

/// Content, toolchain and SDK identity; app plans and worktree locations are absent.
pub fn key() -> Result<String> {
    key_with(|file| fs::read(file))
}

fn key_with(read: impl Fn(&Path) -> std::io::Result<Vec<u8>>) -> Result<String> {
    Ok(Recipe::new(ResidentKind::Core).key(read)?.key)
}

const SDK: &str = "iphonesimulator";
pub(super) const TRIPLE: &str = "arm64-apple-ios16.0-simulator";
const ARCHIVE: &str = "libexact_apple_development.a";
const LINK: &str = "resident link";

pub(super) fn authored_inert(plan: &exact_plan::Plan) -> bool {
    crate::selection::native_property(plan, &[exact_schema::PropId::Inert])
}

pub(super) fn status_observation(
    simulator: bool,
    app: &str,
    source: &Path,
    sources: &mut Vec<PathBuf>,
    args: &mut Vec<String>,
) {
    if simulator
        && source.starts_with(root().join("target/status-observer"))
        && ["status-", "inert-", "closed-status-"]
            .iter()
            .any(|prefix| app.starts_with(prefix))
    {
        args.extend(strings(&["-D", "STATUS_OBSERVATION"]));
        if app == "inert-release-post-removed" {
            args.extend(strings(&["-D", "STATUS_POST_OMITTED"]));
        }
        sources.extend(
            ["Tree", "InertWitness"]
                .map(|name| root().join(format!("apple/tool/tests/accessibility/{name}.swift"))),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResidentKind {
    Core,
    Calls,
    Canvas,
    CanvasCalls,
}

impl ResidentKind {
    pub(super) fn for_plan(bytes: &[u8], draws: bool) -> Result<Self> {
        let calls = !crate::selection::app_sources(bytes)?.is_empty();
        Ok(match (draws, calls) {
            (false, false) => Self::Core,
            (false, true) => Self::Calls,
            (true, false) => Self::Canvas,
            (true, true) => Self::CanvasCalls,
        })
    }

    pub(super) fn draws(self) -> bool {
        matches!(self, Self::Canvas | Self::CanvasCalls)
    }

    pub(super) fn calls(self) -> bool {
        matches!(self, Self::Calls | Self::CanvasCalls)
    }
}

pub(super) struct Recipe {
    pub(super) kind: ResidentKind,
    /// Sends HTTP requests, runs `app.ts` and keeps `persist` state itself. In a session, the
    /// client answers requests and calls, and nothing outlives the launch.
    pub(super) live: bool,
}

impl Recipe {
    pub(super) fn new(kind: ResidentKind) -> Self {
        Self { kind, live: false }
    }

    /// The host a person runs (LLP 1199 D3).
    pub(super) const LIVE: Self = Self {
        kind: ResidentKind::Core,
        live: true,
    };

    pub(super) fn archive(&self) -> &'static str {
        match self.kind {
            ResidentKind::Core => "rust-vectors-native",
            ResidentKind::Calls => "rust-app-calls",
            ResidentKind::Canvas => "rust-canvas-draw",
            ResidentKind::CanvasCalls => "rust-canvas-calls",
        }
    }

    fn packages(&self) -> &'static [&'static str] {
        &["exact-apple-development", "exact-apple-tool"]
    }

    pub(super) fn rust_features(&self) -> Option<&'static str> {
        match self.kind {
            ResidentKind::Core if self.live => {
                Some("exact-apple-session/gestures,exact-apple-session/ibex-carrier")
            }
            ResidentKind::Calls | ResidentKind::CanvasCalls => Some("app-calls"),
            _ => None,
        }
    }

    pub(super) fn cache_recipe(&self) -> String {
        let version = match self.kind {
            ResidentKind::Core if self.live => "resident-simulator-pack-v1",
            ResidentKind::Core => "resident-all-v1",
            ResidentKind::Calls => "resident-app-calls-v1",
            ResidentKind::Canvas => "resident-canvas-draw-v1",
            ResidentKind::CanvasCalls => "resident-canvas-calls-v1",
        };
        let features = self.rust_features().unwrap_or_default();
        format!("{TRIPLE};{version};{features}")
    }

    fn key(&self, read: impl Fn(&Path) -> std::io::Result<Vec<u8>>) -> Result<Identity> {
        input_key(&root(), self.packages(), SDK, &self.cache_recipe(), read)
    }

    pub(super) fn rust_flags(&self, development: bool, app: Option<Configuration>) -> String {
        let shared = app.is_none();
        let app = app.unwrap_or_default();
        let canvas = self.kind.draws();
        let flags: Vec<_> = cfgs([
            (true, "exact_typography"),
            (true, "exact_native"),
            (shared || app.button_hints, "exact_advisory"),
            (shared || app.press_detail, "exact_press_detail"),
            (true, "exact_scene_admission"),
            (canvas, "exact_canvas_draw"),
            (canvas, "exact_apple_canvas"),
            (!canvas, "exact_vectors"),
            (!canvas, "exact_vector_images"),
            (!canvas, "exact_select_control"),
            (!canvas, "exact_live_options"),
            (!canvas, "exact_switch_control"),
            (!canvas, "exact_grouped_rows"),
            (!canvas, "exact_key_routes"),
            (!canvas || app.localized, "exact_wall_clock"),
            (!canvas || app.localized, "exact_localized"),
            (self.kind.calls(), "exact_app_calls"),
            (shared || app.markdown, "exact_apple_markdown"),
            (development && canvas, "exact_canvas_measure"),
            (development, IOS_DEVELOPMENT),
            (app.app_http || self.live, "exact_app_http"),
            (self.live, "exact_root_settings"),
            (app.images, "exact_canvas_images"),
            (app.field_events, "exact_canvas_field_events"),
            (app.field_keys, "exact_key_routes"),
            (app.clock, "exact_canvas_seek"),
        ])
        .collect();
        format!("['{}']", flags.join("','"))
    }

    pub(super) fn swift_defines(&self) -> impl Iterator<Item = String> + '_ {
        let ordinary = !self.kind.draws();
        swift_defines([
            (true, "RESIDENT"),
            (self.live, "TRANSPORT"),
            (true, "SCROLL"),
            (ordinary, "ACCESSIBILITY_HIDDEN"),
            (true, "REPORTS"),
            (ordinary, "IMAGE_REPORTS"),
            (true, "CLOCK"),
            (true, "HEADING"),
            (true, "BUTTON"),
            (true, "FIELD"),
            (true, "APPEARANCE"),
            (true, "BOX_PAINT"),
            (true, "TEXT_STYLES"),
            (true, "TYPOGRAPHY"),
            (true, "NATIVE_HINTS"),
            (true, "ALERTS"),
            (true, "VISUAL_STYLE"),
            (true, "SNAP"),
            (true, "NAV_CHROME"),
            (true, "HREFS"),
            (true, "VIEWPORT"),
            (true, "DOCUMENT_HEAD"),
            (true, "LANDMARKS"),
            (ordinary, "STATUS_ANNOUNCEMENTS"),
            (ordinary, "AUTHORED_INERT"),
            (true, "COLOUR_SCOPES"),
            (ordinary, "IMAGES"),
            (ordinary, "IMAGE_CONTROL_HIT"),
            (ordinary, "VECTORS"),
            (true, "ACCESSIBILITY"),
            (true, "TEST_IDENTIFIERS"),
            (ordinary, "ACCEPTANCE"),
            (true, "NAVIGATION"),
            (true, "ROUTED_PAINT"),
            (true, "DEVELOPMENT"),
            (self.kind.calls(), "APP_CALLS"),
            (!ordinary, "CANVAS"),
            (!ordinary, "CANVAS_DEVELOPMENT"),
        ])
    }

    pub(super) fn ordinary_swift_flags(&self) -> impl Iterator<Item = String> + '_ {
        strings(SWIFT_IMAGES)
            .into_iter()
            .chain(strings(SWIFT_VECTORS))
            .chain(strings(SWIFT_NATIVE_HINTS))
            .chain(strings(SWIFT_SCENE_ADMISSION))
            .chain(strings(&["-D", "FIELD_CHANGE"]))
            .chain(self.swift_defines())
            .chain(swift_args(
                "-D",
                [
                    "FIELD_POLICY",
                    "FIELD_INPUT",
                    "FIELD_KEYS",
                    "HOVER",
                    "CAPTURED_SESSION",
                    "CAPTURED_CLOCK",
                    "CAPTURED_SHOWN",
                    "DIALOG_COMMANDS",
                    "BACK_GUARDS",
                ],
            ))
    }

    fn selection(&self, sdk: String, swift: String) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("catalogue".into(), self.archive().into()),
            ("deployment target".into(), TRIPLE.into()),
            ("mode".into(), "development".into()),
            ("sdk".into(), sdk),
            ("rust flag selection".into(), self.rust_flags(true, None)),
            (
                "rust features".into(),
                self.rust_features().unwrap_or("default").into(),
            ),
            ("swift flag selection".into(), swift),
        ])
    }
}

pub(super) fn swift_flag_selection(args: &[String]) -> String {
    std::iter::once(SWIFT_OPTIMIZATION)
        .chain(
            args.windows(2)
                .filter(|pair| matches!(pair[0].as_str(), "-D" | "-Xcc" | "-framework"))
                .flat_map(|pair| pair.iter().map(String::as_str)),
        )
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) struct Identity {
    pub(super) key: String,
    sdk: String,
}

pub(super) fn input_key(
    workspace: &Path,
    names: &[&str],
    sdk_name: &str,
    recipe: &str,
    read: impl Fn(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<Identity> {
    let manifest = workspace.join("Cargo.toml");
    let path = manifest.to_str().ok_or("Cargo.toml path is not UTF-8")?;
    let args = catalogue::metadata_args(Some(path));
    let output = run("cargo", &args).map_err(catalogue::metadata_failure)?;
    let metadata: serde_json::Value = serde_json::from_str(&output)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata lacks packages")?;
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or("cargo metadata lacks resolved dependencies")?;
    let workspace_members = metadata["workspace_members"]
        .as_array()
        .ok_or("cargo metadata lacks workspace members")?
        .iter()
        .map(serde_json::Value::as_str)
        .collect::<Option<BTreeSet<_>>>()
        .ok_or("cargo metadata has an invalid workspace member")?;
    let mut pending = names
        .iter()
        .map(|name| {
            packages
                .iter()
                .find(|p| p["name"] == *name && p["source"].is_null())
                .and_then(|p| p["id"].as_str())
                .ok_or_else(|| format!("missing workspace package {name}"))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut selected = BTreeSet::new();
    let mut roots = BTreeSet::new();
    let mut membership = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if !selected.insert(id) {
            continue;
        }
        let package = packages
            .iter()
            .find(|p| p["id"] == id)
            .ok_or("resolved package is missing")?;
        let identity = if package["source"].is_null() {
            let manifest = package["manifest_path"]
                .as_str()
                .ok_or("package lacks manifest")?;
            let relative = Path::new(manifest)
                .strip_prefix(workspace)
                .map_err(|e| e.to_string())?;
            roots.insert(relative.parent().ok_or("manifest lacks directory")?);
            (0, relative.as_os_str().as_encoded_bytes())
        } else {
            (1, id.as_bytes())
        };
        membership.insert(identity, workspace_members.contains(id));
        let node = nodes
            .iter()
            .find(|n| n["id"] == id)
            .ok_or("resolved dependency node is missing")?;
        for dependency in node["deps"]
            .as_array()
            .ok_or("resolved dependency list is missing")?
        {
            let kinds = dependency["dep_kinds"]
                .as_array()
                .ok_or("resolved dependency lacks kind")?;
            if kinds
                .iter()
                .any(|kind| kind["kind"].as_str() != Some("dev"))
            {
                pending.push(
                    dependency["pkg"]
                        .as_str()
                        .ok_or("resolved dependency lacks package id")?,
                );
            }
        }
    }
    let mut args = catalogue::source_args(workspace, roots);
    args.extend(strings(&[
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "toolchain/device/release.toml",
        catalogue::REMAP_WRAPPER,
    ]));
    let mut hash = Sha256::new();
    hash.update((membership.len() as u64).to_le_bytes());
    for ((origin, id), member) in membership {
        hash.update([origin, u8::from(member)]);
        hash.update((id.len() as u64).to_le_bytes());
        hash.update(id);
    }
    let files = run("git", &args)?;
    hash_files(&mut hash, workspace, &files, &read)?;
    let env: BTreeMap<std::ffi::OsString, std::ffi::OsString> = std::env::vars_os().collect();
    let cargo_home = cargo_home(workspace, &env);
    hash_build_inputs(&mut hash, workspace, &env, cargo_home.as_deref(), &read)?;
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"]))?;
    for identity in [
        run("cargo", &strings(&["-V"]))?,
        run("rustc", &strings(&["-vV"]))?,
        run_swift(
            &strings(&["--sdk", sdk_name, "swiftc", "--version"]),
            &workspace.join("target/skelios"),
        )?,
        sdk.clone(),
        fs::read_to_string(Path::new(&sdk).join("SDKSettings.json"))?,
        recipe.into(),
    ] {
        hash.update((identity.len() as u64).to_le_bytes());
        hash.update(identity.as_bytes());
    }
    Ok(Identity {
        key: format!("{:x}", hash.finalize()),
        sdk: Path::new(&sdk)
            .file_name()
            .ok_or("SDK path has no name; repair the selected Xcode SDK")?
            .to_string_lossy()
            .into_owned(),
    })
}

fn hash_build_inputs(
    hash: &mut Sha256,
    workspace: &Path,
    env: &BTreeMap<std::ffi::OsString, std::ffi::OsString>,
    cargo_home: Option<&Path>,
    read: impl Fn(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<()> {
    catalogue::frame(hash, b"prebuilt-env-v1");
    for (name, value) in env {
        if catalogue::build_environment(name) {
            catalogue::frame(hash, name.as_encoded_bytes());
            catalogue::frame(hash, value.as_encoded_bytes());
        }
    }
    catalogue::frame(hash, b"prebuilt-cargo-config-v1");
    catalogue::hash_cargo_config(hash, workspace, cargo_home, read, true, |_| {})
}

fn hash_files(
    hash: &mut Sha256,
    workspace: &Path,
    files: &str,
    read: impl Fn(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<()> {
    for file in files.split_terminator('\0').collect::<BTreeSet<_>>() {
        let path = Path::new(file);
        if path
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("benches" | "target")))
            || (path.components().any(|c| c.as_os_str() == "tests")
                && !file.starts_with("apple/tool/tests/accessibility/")
                && file != "apple/tool/tests/images/MixedChecks.swift"
                && file != "apple/transport/tests/bridge.rs")
            || file.ends_with("_tests.rs")
            || file.ends_with(".md")
        {
            continue;
        }
        hash.update((file.len() as u64).to_le_bytes());
        hash.update(file.as_bytes());
        let bytes = read(&workspace.join(path))
            .map_err(|e| format!("host input {file}: {e}; restore the input before rebuilding"))?;
        // The resident build has no input audit, so hash the raw root manifest bytes.
        // The archive audit refuses builds that read the raw manifest.
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    Ok(())
}

#[cfg(any(unix, test))]
pub(super) struct Building(pub(super) PathBuf);
#[cfg(any(unix, test))]
impl Drop for Building {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
include!("prebuilt_local.rs");

#[cfg(not(unix))]
pub(super) fn prepare_for(_: Recipe, _: impl FnMut(&str) -> Result<()>) -> Result<Prepared> {
    Err(catalogue::requires_mac())
}

/// A cache miss announces compilation; a hit never enters the compilation stage.
pub fn prepare(stage: impl FnMut(&str) -> Result<()>) -> Result<PathBuf> {
    Ok(prepare_for(Recipe::new(ResidentKind::Core), stage)?.host)
}

pub(super) struct Prepared {
    pub(super) host: PathBuf,
    key: String,
    selection: BTreeMap<String, String>,
    steps: [BuildStep; 2],
}

fn step(name: &str, status: BuildStatus, reason: impl Into<String>, started: Instant) -> BuildStep {
    BuildStep {
        name: name.into(),
        status,
        inputs: vec![],
        reason: Some(reason.into()),
        elapsed_ms: Some(started.elapsed().as_millis() as u64),
    }
}

pub(super) fn stamp(session: &str, out: &Path, source: &Path) -> Result<Publication> {
    let data_app = source.parent().ok_or("app source needs a directory")?;
    let claim = || Output::claim(out);
    stamp_with(session, claim, source, data_app, false, |_| Ok(()), None)
}

pub(super) struct Edit<'a> {
    pub previous: &'a Publication,
    pub compiler: Option<&'a mut contract::CompileSession>,
    pub input: Option<BuildInput>,
}

pub(super) fn stamp_with<'a>(
    session: &str,
    output: impl FnOnce() -> Result<Output<'a>>,
    source: &Path,
    data_app: &Path,
    interactive: bool,
    mut stage: impl FnMut(&str) -> Result<()>,
    edit: Option<Edit<'_>>,
) -> Result<Publication> {
    let (previous, compile_session, input) = edit
        .map(|edit| (Some(edit.previous), edit.compiler, edit.input))
        .unwrap_or_default();
    let app = source.parent().ok_or("app source needs a directory")?;
    if previous.is_none() {
        resident::Resident::validate(session, app)?;
    }
    let manifest = resident::admit_manifest(app)?;
    reject_if!(previous.is_some_and(|old| old.manifest().declared) && !manifest.declared =>
        "captured app.json is missing; restore it or close and reopen the iOS host");
    let plan_started = Instant::now();
    let editing = compile_session.is_some();
    let failure = |mut errors: Vec<contract::CompileError>| {
        // A single diagnostic can name its input directly. For a group, require
        // a related file for each error so an outside path cannot hide another error.
        let unreadable = |e: &contract::CompileError| {
            e.id.ends_with("-unreadable")
                && (errors.len() == 1 || e.related.iter().any(|r| r.file.is_some()))
        };
        return_if!(editing && !errors.is_empty() && errors.iter().all(unreadable) =>
            Failure::Compile(Box::new(errors.swap_remove(0))));
        let checks = errors
            .into_iter()
            .map(|e| crate::failure::check_failed(e.to_string(), &["exact", "build", "ios"]));
        Failure::Admission(checks.collect())
    };
    let target = origin::Target::Resident;
    let ((plan, map), _) =
        origin::compile_for_build(compile_session, source, target, false, failure)?;
    if previous.is_some() {
        resident::Resident::validate(session, app)?;
    }
    resident::check_swift(app, &manifest, &plan)?;
    let haptics = haptics::Patterns::for_plan(app, &manifest.json, &plan)?;
    let (surfaces, vector_data) = resident::admit(&plan, &map, app, data_app, None)?;
    let output = output()?;
    let drawers = surfaces.drawers;
    let bytes = plan.encode();
    let kind = ResidentKind::for_plan(&bytes, !drawers.is_empty())?;
    let mut plan_step = step(
        "hello.plan",
        BuildStatus::Rebuilt,
        if input.is_some() {
            "compiled the edited app input"
        } else {
            "compiled the app publication"
        },
        plan_started,
    );
    plan_step.inputs.extend(input);
    let (mut recipe, mut app_code) = (Recipe::new(kind), None);
    if interactive && !kind.draws() {
        recipe = Recipe::LIVE;
        // npm packages resolve from the app's own directory, not from the private copy.
        app_code =
            app_bytecode::resolve(data_app, &plan, &map, true, false).map_err(Failure::check)?;
    }
    let prepared = if kind.draws() {
        stage("compile")?;
        let host = output.path.join("canvas-host");
        fs::create_dir_all(&host)?;
        let options = Options::development(true);
        let archive_started = Instant::now();
        let canvas = super::canvas::prepare(
            data_app,
            &host,
            options,
            drawers.clone(),
            super::canvas::Host::Resident(kind),
            surfaces.has_undrawn,
            &plan,
        )?;
        let archive_step = step(
            ARCHIVE,
            BuildStatus::Rebuilt,
            "linked the selected data crate and Canvas 2D adapter",
            archive_started,
        );
        let link_started = Instant::now();
        let mut swift_selection = String::new();
        app_product_at(
            options,
            ("host", &root().join("apple/development/app.contract")),
            false,
            false,
            Some(("host", &host, &recipe)),
            BuildAction::RecordSwift {
                selection: &mut swift_selection,
                archive: None,
            },
            Some(&canvas),
        )?;
        let link_step = step(
            LINK,
            BuildStatus::Rebuilt,
            "linked the app-specific Canvas 2D host",
            link_started,
        );
        let identity = recipe.key(|path| fs::read(path))?;
        let key = digest(&fs::read(host.join("Hello.app/Hello"))?);
        let mut selection = recipe.selection(identity.sdk, swift_selection);
        selection.extend([
            ("rust flag selection".into(), canvas.rust_flags),
            ("rust features".into(), canvas.rust_features),
        ]);
        Prepared {
            host,
            key,
            selection,
            steps: [archive_step, link_step],
        }
    } else {
        prepare_for(recipe, &mut stage)?
    };
    let mut steps = vec![plan_step];
    steps.extend(prepared.steps);
    stage("bundle assembly")?;
    let assembly_started = Instant::now();
    let out = output.path;
    let bundle = out.join("Hello.app");
    if bundle.exists() {
        fs::remove_dir_all(&bundle)?;
    }
    resident::copy(&prepared.host.join("Hello.app"), &bundle)?;
    haptics.stage(&bundle)?;
    fs::copy(prepared.host.join("link.map"), out.join("link.map"))?;
    let identifier = format!("org.exact.skeleton.{}.development.{session}", manifest.id);
    reject_if!(!exact_apple_stamp::plist::background_tasks_from_manifest(&identifier, &manifest)
        .map_err(|e| e.to_string())?
        .is_empty() =>
        "background_tasks require a linked iOS app with pre-scene launch registration; build a standalone iOS app instead".into());
    let app_fonts = exact_apple_stamp::plist::collect_bundled_fonts(app, &plan);
    let mut opts = publication::plist_options(
        &identifier,
        &manifest.name,
        false,
        publication::supports_multiple_scenes(&plan),
        app_fonts,
        &manifest,
    )?
    .with_protocol_routes(exact_module_schema::local::protocol_routes(app)?);
    opts.app_accent = exact_core_link::app_accent(&plan);
    let plist = exact_apple_stamp::plist::render_info_plist(&opts);
    fs::write(bundle.join("Info.plist"), &plist)?;
    fs::write(bundle.join("hello.plan"), &bytes)?;
    publication::stage_font_stacks(&bundle, &plan)?;
    if kind.draws() {
        fs::write(
            bundle.join("canvas-drawers.json"),
            serde_json::to_vec(&drawers)?,
        )?;
    }
    fs::write(bundle.join("vectors.bin"), vector_data)?;
    if let Some(code) = app_code {
        fs::write(bundle.join("app.ibc"), code)?;
    }
    let sites = map.development_table(&bytes, app)?;
    // XST carries the plan digest in its header.
    let key = format!(
        "{:x}",
        sha2::digest::Output::<Sha256>::from_slice(&sites[4..36])
    );
    fs::write(bundle.join("hello.sites"), sites)?;
    fs::write(
        bundle.join("hello.selections"),
        map.selection_table(&bytes, app)?,
    )?;
    if app.join("assets").is_dir() {
        resident::copy(&app.join("assets"), &bundle.join("assets"))?;
        exact_apple_stamp::stamp::bake_svg_images(&bundle, &map)
            .map_err(|e| Failure::check(e.to_string()))?;
    }
    steps.push(step(
        "bundle assembly",
        BuildStatus::Rebuilt,
        "stamped the app into the resident bundle",
        assembly_started,
    ));
    let signing_started = Instant::now();
    publication::sign_simulator(&bundle)?;
    steps.push(step(
        "signing",
        BuildStatus::Rebuilt,
        "signed the assembled bundle ad hoc",
        signing_started,
    ));
    let executable = bundle.join("Hello");
    let product = publication::measure_product(&out, bundle, executable, identifier)?;
    write_pretty(out.join("product.json"), &product)?;
    let record = BuildRecord {
        target: "ios/publication".into(),
        key,
        previous_key: previous.map(|publication| publication.build().key.clone()),
        steps,
        publication: Some(BuildPublication {
            selection: prepared.selection,
            cache_key: prepared.key,
            executable_bytes: product.executable_bytes,
            bundle_bytes: product.bundle_bytes,
            open_reused: None,
            reinstalled: false,
            plan_replaced_in_place: None,
            live_plan_revision: None,
        }),
    };
    Ok(Publication::new(
        product, record, output, data_app, manifest,
    ))
}

/// Compile the clock for the selected SDK. The caller chooses which link step consumes it.
pub fn compile_clock_object(
    sdk_name: &str,
    triple: &str,
    sdk: &str,
    out: &Path,
    reuse: bool,
) -> Result<PathBuf> {
    let mut clock = strings(&[
        "--sdk",
        sdk_name,
        "clang",
        "-target",
        triple,
        "-isysroot",
        sdk,
        if sdk_name == "macosx" { "-O2" } else { "-Oz" },
        "-c",
    ]);
    clock.extend([
        root().join("apple/swift/Clock.c").display().to_string(),
        "-I".into(),
        root().join("apple/include").display().to_string(),
    ]);
    return_if!(reuse => super::native_views::reuse::clock_object(out, &clock));
    let object = out.join("Clock.o");
    clock.extend(["-o".into(), object.display().to_string()]);
    run("xcrun", &clock)?;
    Ok(object)
}

#[cfg(test)]
#[path = "prebuilt_tests.rs"]
mod tests;
