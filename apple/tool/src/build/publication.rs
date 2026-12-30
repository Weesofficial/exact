//! The signed product and the decisions returned by its build.
use super::*;
use exact_apple_stamp::plist::Entitlements;
use exact_session_host::{BuildInput, BuildRecord};

pub(super) fn check_extensions(
    app_dir: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    shares: bool,
) -> Result<()> {
    widgets::own::check(app_dir, manifest)?;
    widgets::declared::entries(app_dir, manifest)?;
    share_target::check(&manifest.json, plan, shares).map_err(Failure::check)
}

pub(super) fn development_sites(
    map: &contract::SourceMap,
    bytes: &[u8],
    origin: Option<&origin::Origin>,
) -> Result<Vec<u8>> {
    // Opening a collection adds the slot that holds the visible rows.
    let running;
    let plan = if let Some(origin) = origin {
        running = exact_engine_origin::Collecting::running_plan(&origin.envelope)?.encode();
        &running[..]
    } else {
        bytes
    };
    Ok(map.development_table(plan, map.compiled_app_root())?)
}

/// Writes the tables with which a development session finds the source of an element.
pub(super) fn stage_tables(
    bundle: &Path,
    app_dir: &Path,
    map: &contract::SourceMap,
    bytes: &[u8],
    origin: Option<&origin::Origin>,
    resident: bool,
) -> Result<()> {
    let sites = development_sites(map, bytes, origin)?;
    fs::write(bundle.join("hello.sites"), sites)?;
    if resident {
        let selections = map.selection_table(bytes, app_dir)?;
        fs::write(bundle.join("hello.selections"), selections)?;
    }
    Ok(())
}

/// Resolve the ID before linking because the Simulator reads its Keychain
/// group from the executable even when the bundle has an ad hoc signature.
pub(super) fn manifest_id(
    action: &BuildAction<'_>,
    manifest: &contract::Manifest,
    options: Options,
) -> Result<Option<String>> {
    let bundle = exact_apple_stamp::plist::bundle_id_override(manifest);
    let declared = exact_apple_stamp::plist::declared_bundle_id(manifest);
    let id = match (action, declared) {
        (_, Some(id)) if action.uses_app_id() => id,
        (BuildAction::SignPath { .. }, None) => {
            return Err(Failure::check(
                "Set app.id to sign the app and its extensions.",
            ));
        }
        (BuildAction::LinkSimulatorApp, None) => {
            return Err(Failure::check(
                "--manifest-id requires an explicit app.id in app.json",
            ));
        }
        (BuildAction::Link | BuildAction::LinkOwn(core_product::Own::Core), _) => {
            let device_app = !options.simulator && !options.development;
            return Ok(bundle.filter(|_| device_app).map(str::to_owned));
        }
        _ => return Ok(None),
    };
    exact_apple_stamp::plist::validate_bundle_id(id)
        .map_err(|error| Failure::check(error.message))?;
    Ok(Some(id.to_owned()))
}

pub(super) fn identifier(
    manifest_id: Option<String>,
    (app, engine, flavor): (&str, &str, &str),
    session: Option<&str>,
    probe: Option<&str>,
) -> String {
    if let Some(id) = manifest_id {
        return id;
    }
    let mut id = format!("org.exact.skeleton.{app}{engine}.{flavor}");
    if let Some(session) = session {
        id.push('.');
        id.push_str(session);
    }
    if let Some(probe) = probe {
        id.push_str(".probe.");
        id.push_str(probe);
    }
    id
}

pub(super) fn add_launch_sources(
    sources: &mut Vec<PathBuf>,
    out: &Path,
    options: Options,
    launch_marks: bool,
    audit_launch: Option<&Path>,
) -> Result<()> {
    if options.reference {
        let hooks = swift_hooks::launch_hooks(false, false, false, false, options.simulator)
            .replace(swift_hooks::OPEN_APP_SESSION, "");
        fs::write(out.join("Links.swift"), hooks)?;
        sources.push(out.join("Links.swift"));
    }
    if launch_marks {
        sources.push(root().join("apple/development/LaunchObservation.swift"));
    }
    if let Some(audit) = audit_launch {
        reject_if!(!options.simulator || !launch_marks =>
            "a launch audit requires a simulator development app with transport");
        sources.push(audit.to_path_buf());
    }
    Ok(())
}

#[doc(hidden)]
pub fn build_app_with_launch_audit(
    options: Options,
    app: &str,
    source: &Path,
    audit: &Path,
) -> Result<Product> {
    options.link_standalone(app, source, BuildAction::LinkWithLaunchAudit(audit))
}

#[derive(Serialize)]
#[serde(transparent)]
pub struct Publication {
    product: Product,
    #[serde(skip)]
    build: BuildRecord,
    #[serde(skip)]
    data_app: PathBuf,
    #[serde(skip)]
    _output: fs::File,
    #[serde(skip)]
    manifest: contract::Manifest,
}

pub(super) struct Output<'a> {
    pub(super) path: &'a Path,
    lock: fs::File,
}

impl<'a> Output<'a> {
    pub(super) fn claim(path: &'a Path) -> Result<Self> {
        fs::create_dir_all(path)?;
        let lock = fs::File::open(path)?;
        lock.try_lock().map_err(|e| {
            format!("resident output {} is unavailable: {e}; wait for its owning session or use another output directory", path.display())
        })?;
        Ok(Self { path, lock })
    }
}

impl std::ops::Deref for Publication {
    type Target = Product;

    fn deref(&self) -> &Product {
        &self.product
    }
}

impl Publication {
    pub(super) fn new(
        product: Product,
        build: BuildRecord,
        output: Output<'_>,
        data_app: &Path,
        manifest: contract::Manifest,
    ) -> Self {
        Self {
            product,
            build,
            data_app: data_app.to_path_buf(),
            _output: output.lock,
            manifest,
        }
    }

    pub fn build(&self) -> &BuildRecord {
        &self.build
    }

    pub fn manifest(&self) -> &contract::Manifest {
        &self.manifest
    }

    pub fn replace(
        &self,
        session: &str,
        out: &Path,
        source: &Path,
        input: Option<BuildInput>,
    ) -> Result<Self> {
        self.replace_in(None, session, out, source, input)
    }

    pub fn replace_in(
        &self,
        compile_session: Option<&mut contract::CompileSession>,
        session: &str,
        out: &Path,
        source: &Path,
        input: Option<BuildInput>,
    ) -> Result<Self> {
        prebuilt::stamp_with(
            session,
            || Output::claim(out),
            source,
            &self.data_app,
            prebuilt::Mode::Session,
            |_| Ok(()),
            Some(prebuilt::Edit {
                previous: self,
                compiler: compile_session,
                input,
            }),
        )
    }
}

pub(super) use exact_apple_stamp::plist::supports_multiple_scenes;

/// Derive a per-app RFC-3986 URL scheme from its bundle identifier so multiple
/// installed `exact3` iOS apps do not collide on the global `exact3://` scheme
/// when opened by external launchers.
pub(super) fn app_url_scheme(identifier: &str) -> String {
    let stripped = identifier
        .strip_prefix("org.exact.skeleton.")
        .or_else(|| identifier.strip_prefix("org.exact3."))
        .or_else(|| identifier.strip_prefix("org.exact."))
        .unwrap_or(identifier);
    let mut scheme = String::from("exact3-");
    let mut last_dash = true;
    for b in stripped.bytes() {
        if b.is_ascii_alphanumeric() {
            scheme.push(b.to_ascii_lowercase() as char);
            last_dash = false;
        } else if !last_dash {
            scheme.push('-');
            last_dash = true;
        }
    }
    while scheme.ends_with('-') {
        scheme.pop();
    }
    if scheme == "exact3" {
        "exact3-app".to_owned()
    } else {
        scheme
    }
}

#[derive(Clone, Debug)]
pub(super) struct ProductNames {
    pub product: String,
    pub module: String,
    pub display_name: Option<String>,
}

impl ProductNames {
    /// Derive `PRODUCT_NAME`, the Swift module name, and optional
    /// `CFBundleDisplayName` for a linked Apple app. App-independent shared hosts
    /// (resident, `dev-device`, module-host, and reference builds) keep `"Hello"` and
    /// `"ExactHello"`.
    pub(super) fn for_build(manifest: &contract::Manifest, shared_host: bool) -> Result<Self> {
        if shared_host || manifest.name.trim().is_empty() {
            return Ok(Self {
                product: "Hello".into(),
                module: "ExactHello".into(),
                display_name: None,
            });
        }
        let product = exact_apple_stamp::plist::product_name(&manifest.name);
        let name_key = exact_apple_stamp::plist::manifest_name_key(manifest);
        exact_apple_stamp::plist::validate_plist_xml_string(name_key, &product)
            .map_err(crate::Failure::check)?;
        let (display_key, declared) = exact_apple_stamp::plist::manifest_display_entry(manifest);
        exact_apple_stamp::plist::validate_plist_xml_string(display_key, declared)
            .map_err(crate::Failure::check)?;
        let display_name = (declared != product).then(|| declared.to_owned());
        Ok(Self {
            product,
            module: exact_apple_stamp::plist::APP_MODULE.into(),
            display_name,
        })
    }

    pub(super) fn with_resolved_module(&self, mut is_taken: impl FnMut(&str) -> bool) -> Self {
        let mut resolved = self.clone();
        while is_taken(&resolved.module) {
            resolved.module.push_str("App");
        }
        resolved
    }

    pub(super) fn apply(&self, opts: &mut exact_apple_stamp::plist::PlistOptions) {
        opts.bundle_name = self.product.clone();
        opts.executable_name = self.product.clone();
        opts.module_name = self.module.clone();
        opts.display_name = self.display_name.clone();
    }

    pub(super) fn bundle_dir(&self) -> String {
        format!("{}.app", self.product)
    }

    pub(super) fn prepare(
        out: &Path,
        manifest: &contract::Manifest,
        shared_host: bool,
        output: Option<&Output<'_>>,
    ) -> Result<(Self, PathBuf, PathBuf, Option<tempfile::TempDir>)> {
        let names = Self::for_build(manifest, shared_host)?;
        let stage = output
            .map(|o| exact_native_cache::swift::stage(o.path))
            .transpose()?;
        let bundle = stage
            .as_ref()
            .map_or(out, |s| s.path())
            .join(names.bundle_dir());
        prepare_bundle(&bundle)?;
        let executable = bundle.join(&names.product);
        Ok((names, bundle, executable, stage))
    }
}

pub(super) fn plist_options(
    identifier: &str,
    name: &str,
    high_refresh: bool,
    multiple_scenes: bool,
    app_fonts: Vec<String>,
    manifest: &contract::Manifest,
) -> Result<exact_apple_stamp::plist::PlistOptions> {
    let mut opts = exact_apple_stamp::plist::PlistOptions::minimal(identifier, name);
    opts.url_schemes = vec![app_url_scheme(identifier), "exact3".into()];
    opts.high_refresh = high_refresh;
    opts.multiple_scenes = multiple_scenes;
    opts.app_fonts = app_fonts;
    opts.with_manifest(manifest)
        .map_err(|error| Failure::check(error.message))
}

/// The rows of the world table: a package for each of `worlds`, a type for each of `surfaces`.
pub fn worlds(manifest: &serde_json::Value) -> Result<std::collections::BTreeMap<String, String>> {
    let mut rows = world_packages(manifest)?;
    contract::surfaces::declare(manifest, &mut rows)?;
    Ok(rows)
}

fn world_packages(
    manifest: &serde_json::Value,
) -> Result<std::collections::BTreeMap<String, String>> {
    let mut out = std::collections::BTreeMap::new();
    let_or_return!(Some(raw) = manifest.get("worlds") => Ok(out));
    let map = raw
        .as_object()
        .ok_or("worlds must be an object mapping canvas surface names to world package names")?;
    for (surface, pkg) in map {
        reject_if!(surface.trim().is_empty() => "worlds surface name must not be empty");
        let crate_name = pkg
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("worlds.{surface} must be a non-empty world package name"))?;
        out.insert(surface.clone(), crate_name.to_string());
    }
    Ok(out)
}

pub(super) fn launch_link(manifest: &serde_json::Value) -> Result<bool> {
    let_or_return!(Some(apple) = manifest.get("apple") => Ok(true));
    let apple = apple
        .as_object()
        .ok_or("apple must be an object; use {\"launchLink\": false} to opt out")?;
    apple.get("launchLink").map_or(Ok(true), |value| {
        value
            .as_bool()
            .ok_or_else(|| "apple.launchLink must be true or false; use false to opt out".into())
    })
}

pub fn outcome(product: &Product) -> Result<Outcome> {
    let mut outcome = Outcome::new(
        serde_json::to_value(product).unwrap(),
        "The Apple bundle is linked.",
    );
    for path in [
        product.executable.clone(),
        product.bundle.join("Info.plist"),
        product.bundle.parent().unwrap().join("link.map"),
    ] {
        outcome.artifacts.push(artifact(&path)?);
    }
    for path in [
        product.bundle.join("hello.plan"),
        product.bundle.with_file_name(delivery::EXPRESSION_RECORD),
    ] {
        if path.exists() {
            outcome.artifacts.push(artifact(&path)?);
        }
    }
    signing_artifacts(&mut outcome, product)?;
    Ok(outcome)
}

/// The app's entitlements, its manifest, and whether its share extension reads kept secrets.
pub(super) type DeviceSigning<'a> = (Entitlements, &'a contract::Manifest, bool);

type Extension = (
    PathBuf,
    &'static str,
    fn(&Entitlements, &contract::Manifest) -> Entitlements,
);

/// The nested bundles that need a profile and entitlements of their own.
fn extensions(bundle: &Path) -> [Extension; 3] {
    [
        (
            share_target::EXTENSION.into(),
            "share-entitlements.plist",
            Entitlements::share_extension,
        ),
        (
            widgets::EXTENSION.into(),
            exact_apple_stamp::stamp::WIDGET_ENTITLEMENTS,
            Entitlements::widget_extension,
        ),
        (
            watch::path(bundle),
            "watch-entitlements.plist",
            Entitlements::watch_app,
        ),
    ]
}

/// Only declarations selected for this link can authorize nested code.
pub(super) fn declared_extensions(
    app: &Entitlements,
    manifest: &contract::Manifest,
    share_reads_secrets: bool,
    compiled: Vec<super::extensions::Compiled>,
    sdk: exact_apple_stamp::SdkTarget,
) -> crate::sign::Extensions {
    use crate::sign::Extension;
    let mut extensions = BTreeMap::new();
    let mut generated = |path: &str, entitlements| {
        let executable = Path::new(path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        extensions.insert(
            path.into(),
            Extension {
                executable,
                entitlements,
            },
        );
    };
    if manifest.json.get("share_target").is_some() {
        let mut share = app.share_extension(manifest);
        if share_reads_secrets {
            share.read_keychain_of(app);
        }
        generated(share_target::EXTENSION, share);
    }
    if super::actor::has_widget_bundle(manifest) {
        generated(widgets::EXTENSION, app.widget_extension(manifest));
    }
    for product in compiled {
        // A compiled product does not inherit the containing app's grants.
        let entitlements =
            Entitlements::new(&Default::default(), &product.id, sdk, true, false, false);
        extensions.insert(
            product.path,
            Extension {
                executable: product.executable,
                entitlements,
            },
        );
    }
    extensions
}

pub(super) fn signing_inputs(
    bundle: &Path,
    app: &Entitlements,
    manifest: &contract::Manifest,
    share_reads_secrets: bool,
) -> Result<BTreeMap<PathBuf, Entitlements>> {
    let mut inputs = BTreeMap::new();
    for (path, name, derive) in extensions(bundle) {
        let file = bundle.with_file_name(name);
        if bundle.join(&path).is_dir() {
            let mut extension = derive(app, manifest);
            if path == watch::path(bundle) {
                watch::sign_health(&bundle.join(&path), &mut extension)?;
            }
            if share_reads_secrets && path == Path::new(share_target::EXTENSION) {
                extension.read_keychain_of(app);
            }
            fs::write(file, extension.plist(false))?;
            inputs.insert(path, extension);
        } else if file.try_exists()? {
            fs::remove_file(file)?;
        }
    }
    Ok(inputs)
}

pub(super) fn signing_artifacts(outcome: &mut Outcome, product: &Product) -> Result<()> {
    let app = product.bundle.with_file_name("entitlements.plist");
    if app.exists() {
        outcome.artifacts.push(artifact(&app)?);
        for (path, name, _) in extensions(&product.bundle) {
            if product.bundle.join(path).is_dir() {
                outcome.artifacts.push(artifact(&app.with_file_name(name))?);
            }
        }
    }
    Ok(())
}

/// Writes the drawings, or removes those of an earlier build into the same bundle.
pub(super) fn stage_vectors(bundle: &Path, vectors: Option<&[u8]>) -> Result<()> {
    let file = bundle.join(exact_delivery::VECTORS);
    match vectors {
        Some(bytes) => fs::write(&file, bytes)?,
        None if file.exists() => fs::remove_file(&file)?,
        None => {}
    }
    Ok(())
}

pub(super) fn stage_font_stacks(bundle: &Path, plan: &exact_plan::Plan) -> Result<()> {
    let stacks_file = bundle.join("font-stacks.json");
    if stacks_file.exists() {
        let _ = fs::remove_file(&stacks_file);
    }
    if let Some(stacks_json) = exact_apple_stamp::plist::serialize_custom_font_stacks(plan) {
        fs::write(&stacks_file, stacks_json)?;
    }
    Ok(())
}

pub(super) fn extension_info(
    opts: &exact_apple_stamp::plist::PlistOptions,
    name: &str,
    suffix: &str,
    extension: serde_json::Value,
    simulator: bool,
) -> serde_json::Value {
    let mut info = serde_json::json!({
        "CFBundleIdentifier": format!("{}.{suffix}", opts.bundle_id),
        "CFBundleName": name,
        "CFBundleDisplayName": opts.display_name.as_ref().unwrap_or(&opts.bundle_name),
        "CFBundlePackageType": "XPC!",
        "CFBundleExecutable": name,
        "CFBundleShortVersionString": opts.short_version,
        "CFBundleVersion": opts.build_version,
        "MinimumOSVersion": opts.minimum_os,
        "UIDeviceFamily": opts.device_family,
        "NSExtension": extension
    });
    if !simulator {
        info["UIRequiredDeviceCapabilities"] = serde_json::json!(["arm64"]);
    }
    declare_languages(&mut info, opts);
    info
}

/// An extension or a watch app has a bundle of its own, with the languages of the app.
pub(super) fn declare_languages(
    info: &mut serde_json::Value,
    opts: &exact_apple_stamp::plist::PlistOptions,
) {
    if let Some(info) = info.as_object_mut() {
        info.extend(exact_apple_stamp::plist::language_keys(&opts.languages));
    }
}

pub(super) fn write_pretty(path: impl AsRef<Path>, value: &impl Serialize) -> Result<()> {
    let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) fn prepare_extension(bundle: &Path, info: &serde_json::Value) -> Result<()> {
    fs::create_dir_all(bundle)?;
    let plist = bundle.join("Info.plist");
    write_pretty(&plist, info)?;
    run(
        "/usr/bin/plutil",
        &strings(&["-convert", "binary1", &plist.display().to_string()]),
    )?;
    Ok(())
}

pub(super) fn finish_extension(bundle: &Path, executable: &Path, simulator: bool) -> Result<()> {
    run(
        "xcrun",
        &strings(&["strip", &executable.display().to_string()]),
    )?;
    if simulator {
        sign_simulator(bundle)?;
    }
    Ok(())
}

pub(super) fn sign_simulator(bundle: &Path) -> Result<()> {
    run(
        "/usr/bin/codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            bundle.display().to_string(),
        ],
    )?;
    Ok(())
}

pub(super) fn measure_product(
    out: &Path,
    bundle: PathBuf,
    executable: PathBuf,
    identifier: String,
) -> Result<Product> {
    let executable_bytes = fs::metadata(&executable)?.len();
    let ledger = ledger::of_bundle(&out.join("link.map"), &bundle, &executable)?;
    let bundle_bytes = directory_bytes(&bundle)?;
    Ok(Product {
        bundle_bytes,
        bundle,
        executable,
        identifier,
        executable_bytes,
        ledger,
    })
}

pub(super) fn record_product(
    out: &Path,
    bundle: PathBuf,
    executable: PathBuf,
    identifier: String,
    device: Option<DeviceSigning<'_>>,
) -> Result<Product> {
    let record = bundle.with_file_name("product.json");
    let mut product = measure_product(out, bundle, executable, identifier)?;
    product.bundle = out.join(product.bundle.file_name().ok_or("missing bundle name")?);
    product.executable = product.bundle.join(
        product
            .executable
            .file_name()
            .ok_or("missing executable name")?,
    );
    let attributed = product.ledger.values().sum::<u64>();
    reject_if!(attributed != product.bundle_bytes =>
        "the ledger attributes {attributed} of the bundle's {} bytes",
        product.bundle_bytes);
    let mut receipt = serde_json::to_value(&product).unwrap();
    receipt["signed"] = device.is_none().into();
    if let Some((entitlements, manifest, share_reads_secrets)) = device {
        let nested_code =
            exact_apple_stamp::stamp::nested_code(&product.bundle).map_err(|e| e.message)?;
        fs::write(out.join("entitlements.plist"), entitlements.plist(false))?;
        let extensions = signing_inputs(
            &product.bundle,
            &entitlements,
            manifest,
            share_reads_secrets,
        )?;
        receipt["signing_inputs"] = serde_json::to_value(exact_apple_stamp::stamp::SigningInputs {
            extensions,
            entitlements,
            nested_code,
        })
        .unwrap();
    }
    fs::write(record, serde_json::to_vec_pretty(&receipt).unwrap())?;
    Ok(product)
}

fn directory_bytes(path: &Path) -> Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        bytes += if entry.path().is_dir() {
            directory_bytes(&entry.path())?
        } else {
            entry.metadata()?.len()
        };
    }
    Ok(bytes)
}

pub(super) struct MarkerExpectations<'a> {
    pub flavor: &'a str,
    pub platform: &'a str,
    pub development: bool,
    pub reference: bool,
    pub resident: bool,
    pub launch_marks: bool,
    pub notes_checks: bool,
    pub observed: bool,
    pub own_observed: bool,
    pub admits_canvas: bool,
    pub sites_symbol: &'a str,
}

fn scan_executable_markers(binary: &[u8]) -> [bool; 5] {
    const NEEDLES: [&[u8]; 5] = [
        b"--open-own-url",
        b"org.exact.launch",
        b"accessibility automation entry unavailable",
        b"org.exact.skeleton",
        b"exact-launch-mark",
    ];
    NEEDLES.map(|marker| memchr::memmem::find(binary, marker).is_some())
}

pub(super) fn verify_executable_markers(
    index: &crate::selection::SymbolIndex<'_>,
    binary: &[u8],
    expect: MarkerExpectations<'_>,
) -> Result<()> {
    let [has_open_url, has_launch, has_a11y, has_skeleton, has_launch_mark] =
        scan_executable_markers(binary);
    let sites_linked = if expect.development {
        index.has_c_symbol(expect.sites_symbol)
    } else {
        index.has_c_suffix("_development_sites")
    };
    let markers = [
        (
            "exact_host_create",
            index.has_c_symbol("exact_host_create"),
            expect.resident,
        ),
        ("--open-own-url", has_open_url, expect.development),
        ("ownURL", index.has_root("ownURL"), expect.development),
        ("org.exact.launch", has_launch, expect.launch_marks),
        (
            expect.sites_symbol,
            sites_linked,
            expect.development && !expect.reference,
        ),
        (
            "accessibility automation entry unavailable",
            has_a11y,
            expect.notes_checks,
        ),
        (
            "revisionWork",
            !expect.reference && index.has_root("revisionWork"),
            expect.development && !expect.reference,
        ),
        (
            "sceneDidBecomeActive",
            expect.development && index.has_root("sceneDidBecomeActive"),
            expect.development,
        ),
        ("org.exact.skeleton", has_skeleton, expect.observed),
        ("exact-launch-mark", has_launch_mark, expect.own_observed),
        (
            "exact_snapshot_admits_canvas",
            index.has_c_symbol("exact_snapshot_admits_canvas"),
            expect.admits_canvas,
        ),
    ];
    check_executable_markers(expect.flavor, expect.platform, &markers)
}

pub(super) fn check_executable_markers(
    flavor: &str,
    platform: &str,
    markers: &[(&str, bool, bool)],
) -> Result<()> {
    if let Some((marker, found, _)) = markers.iter().find(|(_, found, want)| found != want) {
        let message = if *found {
            format!(
                "the {flavor} {platform} executable holds {marker:?}; compile the self-open under DEVELOPMENT and the event log under OBSERVATION, and link the launch mark's report into the observed pair only"
            )
        } else {
            format!(
                "the {flavor} {platform} executable lacks {marker:?}, so its absence elsewhere proves nothing; name a marker the instrument links"
            )
        };
        return Err(Failure::finding(message, &build_fix(platform)));
    }
    Ok(())
}

/// Recreate the bundle to drop removed providers and all standalone icons
/// from the previous catalog, including sizes the new build no longer uses.
pub(super) fn prepare_bundle(bundle: &Path) -> Result<()> {
    reject_if!(bundle.is_symlink() => "product bundle cannot be a symlink");
    if bundle.join("ExactModules.json").is_file()
        || bundle.join("Metadata.appintents").is_dir()
        || bundle.join("PlugIns").is_dir()
        || bundle.join("Frameworks").is_dir()
        || bundle.join("Watch").is_dir()
        || bundle.join("Assets.car").is_file()
        || bundle.join("default.metallib").is_file()
    {
        fs::remove_dir_all(bundle)?;
    }
    fs::create_dir_all(bundle)?;
    Ok(())
}

pub(super) enum Signing<'a> {
    Simulator,
    External(DeviceSigning<'a>),
    Development(Box<exact_apple_stamp::stamp::SignBundle>),
}

/// Sign only after stripping and writing the final Info.plist. Measure the signed product.
#[allow(clippy::too_many_arguments)]
pub(super) fn finalize_bundle(
    out: &Path,
    bundle: PathBuf,
    executable: PathBuf,
    identifier: String,
    plist: &str,
    signing: Signing<'_>,
    exported_hooks: &[String],
    app_code: Option<&app_code::Build<'_>>,
) -> Result<Product> {
    let exe = executable.display().to_string();
    // Bare `strip` removes global exports from an executable's dyld export trie.
    let strip = if exported_hooks.is_empty() {
        strings(&["strip", &exe])
    } else {
        strings(&["strip", "-S", "-x", &exe])
    };
    crate::run("xcrun", &strip)?;
    verify_stripped_exports(&executable, exported_hooks)?;
    fs::write(bundle.join("Info.plist"), plist)?;
    let device = match signing {
        Signing::External(inputs) => Some(inputs),
        Signing::Development(sign) => {
            let name = executable
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("missing app executable")?;
            sign(&bundle, name).map_err(actor::signing_error)?;
            None
        }
        Signing::Simulator => {
            native_views::sign_frameworks(&bundle, "-", false)?;
            sign_simulator(&bundle)?;
            if let Some(code) = app_code {
                code.bundle(&bundle).map_err(Failure::check)?;
            }
            None
        }
    };
    record_product(out, bundle, executable, identifier, device)
}

/// Confirm every exported provider C hook remains dynamically exported in the stripped
/// Mach-O executable (`dyld_info -exports`) so `dlsym` can resolve it at runtime.
pub(super) fn verify_stripped_exports(executable: &Path, expected: &[String]) -> Result<()> {
    return_if!(expected.is_empty() => Ok(()));
    let exe = executable.display().to_string();
    let report = crate::run("xcrun", &strings(&["dyld_info", "-exports", &exe]))?;
    let missing: Vec<_> = expected
        .iter()
        .filter(|sym| {
            !report
                .lines()
                .any(|line| line.split_whitespace().next_back() == Some(sym))
        })
        .collect();
    reject_if!(!missing.is_empty() =>
        "stripped iOS executable lost exported provider hooks {missing:?}; preserve exports through stripping");
    Ok(())
}
