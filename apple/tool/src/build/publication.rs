//! The signed product and the decisions returned by its build.
use super::*;
use exact_session_host::{BuildInput, BuildRecord};

pub(super) fn check_extensions(
    manifest: &serde_json::Value,
    plan: &exact_plan::Plan,
    standalone: bool,
) -> Result<()> {
    reject_if!(manifest.pointer("/widgets/0").is_some() => Failure::check(
        "The iOS builder cannot package a WidgetKit extension (.appex). Remove `widgets` from app.json to build the app alone."
    ));
    share_target::check(manifest, plan, standalone).map_err(Failure::check)
}

/// Resolve the ID before linking because the Simulator reads its Keychain
/// group from the executable even when the bundle has an ad hoc signature.
pub(super) fn manifest_id(
    action: &BuildAction<'_>,
    manifest: &contract::Manifest,
    options: Options,
) -> Result<Option<String>> {
    let bundle = exact_apple_stamp::plist::bundle_id_override(manifest);
    let declared = bundle.or(manifest.json["app"]["id"].as_str());
    let id = match (action, declared) {
        (BuildAction::LinkPath { .. } | BuildAction::LinkSimulatorApp, Some(id)) => id,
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
    reject_if!(id.contains('_') =>
        Failure::check("use only letters, digits, periods and hyphens in the iOS bundle identifier"));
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
            false,
            |_| Ok(()),
            Some(prebuilt::Edit {
                previous: self,
                compiler: compile_session,
                input,
            }),
        )
    }
}

/// Whether a UIKit host can open a second scene of `plan`: a route declares a `window=`
/// policy, an action calls `openWindow`, or a link asks for a new window. Gates
/// `UIApplicationSupportsMultipleScenes` (`LLP 1212.003` D2, `P9`).
pub(super) fn supports_multiple_scenes(plan: &exact_plan::Plan) -> bool {
    // Without a router there is no other URL to root a second scene at. A product links no
    // window host then; a development host does, so the plist holds it to the same answer.
    plan.router.is_some()
        && (!plan.route_windows.is_empty()
            || exact_core_link::plan_uses_open_window(plan)
            || exact_core_plan::native_tables::plan_uses_scene_links(plan))
}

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

#[derive(Clone)]
pub(super) struct ProductNames {
    pub product: String,
    pub module: String,
    pub display_name: Option<String>,
}

impl ProductNames {
    /// Derive `PRODUCT_NAME`, NFC Unicode XID Swift module name, and optional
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
        let module = exact_apple_stamp::plist::product_module_name(&product);
        let display_name = (declared != product).then(|| declared.to_owned());
        Ok(Self {
            product,
            module,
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

pub(super) fn worlds(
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

pub(super) fn signing_artifacts(outcome: &mut Outcome, product: &Product) -> Result<()> {
    let app = product.bundle.with_file_name("entitlements.plist");
    if app.exists() {
        outcome.artifacts.push(artifact(&app)?);
        if product.bundle.join(share_target::EXTENSION).is_dir() {
            outcome
                .artifacts
                .push(artifact(&app.with_file_name("share-entitlements.plist"))?);
        }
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
    device: Option<exact_apple_stamp::plist::Entitlements>,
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
    if let Some(entitlements) = device {
        let nested_code =
            exact_apple_stamp::stamp::nested_code(&product.bundle).map_err(|e| e.message)?;
        fs::write(out.join("entitlements.plist"), entitlements.plist(false))?;
        receipt["signing_inputs"] = serde_json::to_value(exact_apple_stamp::stamp::SigningInputs {
            extensions: share_target::signing_inputs(out, &entitlements)?,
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
            index.has_root("sceneDidBecomeActive"),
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
        || bundle.join("PlugIns").is_dir()
        || bundle.join("Frameworks").is_dir()
        || bundle.join("Assets.car").is_file()
    {
        fs::remove_dir_all(bundle)?;
    }
    fs::create_dir_all(bundle)?;
    Ok(())
}

/// Strip the linked executable, verify any exported provider hooks survive stripping,
/// write `Info.plist`, ad-hoc sign simulator bundles, and record the product.
pub(super) fn finalize_bundle(
    out: &Path,
    bundle: PathBuf,
    executable: PathBuf,
    identifier: String,
    plist: &str,
    device: Option<exact_apple_stamp::plist::Entitlements>,
    exported_hooks: &[String],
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
    if device.is_none() {
        native_views::sign_frameworks(&bundle, "-", false)?;
        sign_simulator(&bundle)?;
    }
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
