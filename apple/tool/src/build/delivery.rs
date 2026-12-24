use super::*;
use sha2::{Digest, Sha256};

pub const EXPRESSION_RECORD: &str = "linked-expressions.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedValues {
    pub bodies: Vec<Vec<u8>>,
    pub styles: Vec<String>,
}

impl LinkedValues {
    pub fn collect(plan: &exact_plan::Plan, images: bool) -> std::result::Result<Self, String> {
        let bodies = linked_bodies(plan, images)?;
        let mut styles = std::collections::BTreeSet::new();
        each_style(plan, |_, key| {
            styles.insert(key);
        })?;
        Ok(Self {
            bodies,
            styles: styles.into_iter().collect(),
        })
    }
}

fn each_style(
    plan: &exact_plan::Plan,
    mut visit: impl FnMut(exact_plan::BindingsId, String),
) -> std::result::Result<(), String> {
    exact_core_link::each_uikit_style(plan, &mut |id, key| {
        visit(id, format!("{:x}", Sha256::digest(key.as_bytes())));
    })
}

/// Only builds with a bootstrap can serve as delivery evidence.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildRecord<L = LinkedValues> {
    pub version: u32,
    pub target: String,
    pub executable_sha256: String,
    pub bootstrap_sha256: Option<String>,
    pub links: L,
}

impl<L> BuildRecord<L> {
    pub fn new(executable: &[u8], bootstrap: Option<&[u8]>, links: L) -> Self {
        let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
        Self {
            version: 2,
            target: "ios-arm64".into(),
            executable_sha256: digest(executable),
            bootstrap_sha256: bootstrap.map(digest),
            links,
        }
    }
}

/// Collect the wire keys for a release after UIKit link generation has succeeded.
pub fn linked_bodies(
    plan: &exact_plan::Plan,
    images: bool,
) -> std::result::Result<Vec<Vec<u8>>, String> {
    let usage = exact_core_link::admit_ios(plan, images)?.used;
    let mut bodies = std::collections::BTreeSet::new();
    each_expression(plan, &usage, exact_core_link::DYNAMIC.opcodes, |_, key| {
        bodies.insert(key);
    });
    Ok(bodies.into_iter().map(|key| key.to_vec()).collect())
}

impl BuildRecord {
    /// One binding can lack several alternatives or metric columns.
    pub fn each_missing_style(
        &self,
        plan: &exact_plan::Plan,
        mut missing: impl FnMut(&'static str, u32),
    ) -> std::result::Result<(), String> {
        use exact_core_plan::BindingKey;
        let mut last = None;
        each_style(plan, |id, key| {
            if last != Some(id) && self.links.styles.binary_search(&key).is_err() {
                last = Some(id);
                let row = plan.binding(id);
                missing(
                    row.style_id().map_or("style", |id| id.name()),
                    row.expr.offset,
                );
            }
        })
    }

    /// Count repeated references separately and retain their offsets for diagnostics.
    pub fn each_missing(
        &self,
        plan: &exact_plan::Plan,
        mut missing: impl FnMut(u32),
    ) -> std::result::Result<(), String> {
        use exact_core_plan::AdmissionHost::UIKit;
        let usage = exact_core_link::DYNAMIC
            .admit_on(UIKit, plan, |_, _| {})?
            .used;
        // A candidate must account for every opcode, including ones the build lacks.
        each_expression(
            plan,
            &usage,
            |_| true,
            |offset, key| {
                if self
                    .links
                    .bodies
                    .binary_search_by(|b| b.as_slice().cmp(&key))
                    .is_err()
                {
                    missing(offset);
                }
            },
        );
        Ok(())
    }
}

fn each_expression<'a>(
    plan: &'a exact_plan::Plan,
    usage: &exact_core_plan::Counts,
    opcodes: fn(&str) -> bool,
    mut visit: impl FnMut(u32, exact_plan::CodeSlice<'a>),
) {
    if exact_core_plan::needs_session(plan, usage, opcodes) {
        plan.each_code(&mut |row| {
            if row.len > 0 {
                visit(row.offset, plan.code_at(row));
            }
        });
    }
}

pub(super) fn record_links(
    product: &Product,
    bootstrap: Option<&[u8]>,
    links: Option<&LinkedValues>,
) -> Result<()> {
    let path = product.bundle.with_file_name(EXPRESSION_RECORD);
    let Some(links) = links else {
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(());
    };
    let executable = fs::read(&product.executable)?;
    let record = BuildRecord::new(&executable, bootstrap, links);
    let dir = path.parent().unwrap();
    let temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut writer = std::io::BufWriter::new(temp);
    serde_json::to_writer(&mut writer, &record)?;
    let temp = writer.into_inner().map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// The C declarations of the delivery link unit, kept beside its source.
pub(super) const C_HEADER: &str = include_str!("../../../delivery/include/exact_delivery.h");

/// Validates `app_dir/delivery.json` when present (a build keeps the wall-clock root expiry
/// check that launch omits), appends the delivery header and Swift host source, and returns
/// the canonical JSON bytes to embed in the app bundle. An app without it gets nothing.
pub fn prepare(
    app_dir: &Path,
    header: &mut String,
    sources: &mut Vec<PathBuf>,
    packages: &native_views::local::Packages,
) -> Result<Option<Vec<u8>>> {
    let_or_return!(Some(mut cfg) = read(app_dir)? => Ok(None));
    if let Some(bytes) = &packages.receipt {
        let release: exact_module_schema::local::Release = serde_json::from_slice(bytes)?;
        cfg.linked_capabilities
            .extend(release.delivery_capabilities());
    }
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    exact_delivery::DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    header.push_str(C_HEADER);
    sources.push(root().join("apple/delivery/swift/DeliveryHost.swift"));
    Ok(Some(bytes))
}

fn read(app_dir: &Path) -> Result<Option<exact_delivery::DeliveryBootstrap>> {
    let path = app_dir.join("delivery.json");
    return_if!(!path.is_file() => Ok(None));
    let file = path.display();
    let raw = fs::read(&path)
        .map_err(|e| format!("read {file}: {e}; supply a readable delivery.json"))?;
    let (cfg, _) = exact_delivery::DeliveryBootstrap::parse_and_validate(&raw)
        .map_err(|e| format!("invalid {file}: {e}; fix the signed root or delivery.json fields"))?;
    use exact_module_schema::local::Release;
    reject_if!(cfg
        .linked_capabilities
        .iter()
        .any(|item| item.starts_with(Release::CAPABILITY_PREFIX)) =>
        "delivery.json cannot grant native module capabilities; these come from the linked providers".into());
    Ok(Some(cfg))
}

/// Records the Mac host features a build linked in its bundled `delivery.json`, bound to the
/// `plan.bin` it ships. The installed app and the signer refuse an update whose list names a
/// feature the installed executable lacks (LLP 1172.014 E2).
pub fn record_mac_host<'a>(
    bootstrap: &[u8],
    linked: impl IntoIterator<Item = &'a str>,
    plan: &[u8],
) -> Result<Vec<u8>> {
    use exact_delivery::{DeliveryBootstrap, MAC_HOST, MAC_PLAN};
    let mut cfg: DeliveryBootstrap = serde_json::from_slice(bootstrap)?;
    let caps = &mut cfg.linked_capabilities;
    if caps.iter().any(|cap| cap.starts_with("host.macos.")) {
        return Err("delivery.json cannot declare host.macos capabilities; the Mac build records the features it links".into());
    }
    caps.insert(MAC_HOST.into());
    caps.extend(linked.into_iter().map(|name| format!("{MAC_HOST}.{name}")));
    caps.insert(format!("{MAC_PLAN}{:x}", Sha256::digest(plan)));
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    Ok(bytes)
}

pub(crate) fn check_ios(
    plan: &exact_plan::Plan,
    linked: impl FnOnce() -> Result<bool>,
) -> Option<(&'static str, String)> {
    let (key, missing) = exact_apple_stamp::classify::unlinked_delivery(plan)?;
    if exact_core_plan::any_command(plan, |name, n| {
        name == exact_core_plan::DELIVERY_CHECK && n != 0
    }) {
        return Some((key, "Call deliveryCheck() without arguments. The installed delivery.json supplies the origin.".into()));
    }
    match linked() {
        Ok(true) => None,
        Ok(false) => Some((key, missing.into())),
        Err(error) => Some((key, error.to_string())),
    }
}

pub(crate) fn configured(app_dir: &Path) -> Result<bool> {
    read(app_dir).map(|cfg| cfg.is_some())
}

pub(super) fn link_checks(prefix: &str, header: &mut String, swift: &mut String) {
    use std::fmt::Write;
    let _ = write!(
        header,
        "bool {prefix}take_delivery_check(void *);\nbool {prefix}delivery_checked(void *, uint8_t, uint64_t, bool);\n"
    );
    let _ = write!(
        swift,
        "let takeDeliveryCheck = {prefix}take_delivery_check\nlet deliveryChecked = {prefix}delivery_checked\nextension DeliveryHost.CheckStatus {{ var code: UInt8 {{ switch self {{\n"
    );
    for (code, name) in exact_core_plan::host_facts::DELIVERY_CHECK_STATES
        .iter()
        .enumerate()
    {
        let _ = writeln!(swift, "case .{name}: return {code}");
    }
    swift.push_str("} } }\n");
    swift.push_str(include_str!("../../../delivery/swift/Checks.swift"));
}

/// The delivery hooks a build's `Links.swift` carries: none without `delivery.json`, the
/// session view's, or with them an origin product's start (not its probes), whose scene is
/// the account origin's for an account product.
pub(super) fn hooks(
    json: &Option<Vec<u8>>,
    origin: &Option<origin::Origin>,
    probe: Option<origin_product::Probe<'_>>,
) -> swift_hooks::DeliveryHooks {
    match (json, origin, probe) {
        (None, _, _) => swift_hooks::DeliveryHooks::None,
        (Some(_), Some(origin), None) if origin.account.is_some() => {
            swift_hooks::DeliveryHooks::Account
        }
        (Some(_), Some(_), None) => swift_hooks::DeliveryHooks::Origin,
        (Some(_), _, _) => swift_hooks::DeliveryHooks::View,
    }
}

/// Stages `hello.plan`, optional `app.ibc`, and delivery metadata (`delivery.json` +
/// `delivery-assets.json`) into `bundle` in one place.
pub(super) fn stage_bundle_assets(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
) -> Result<()> {
    let exls = exact_loader::exls::encode_for_plan(plan);
    write_bundle(bundle, canonical, origin, plan, ibc, exls.as_deref())?;
    fs::write(bundle.join("hello.plan"), plan)?;
    for (name, bytes) in [("launch.exls", exls.as_deref()), ("app.ibc", ibc)] {
        let path = bundle.join(name);
        if let Some(bytes) = bytes {
            fs::write(&path, bytes)?;
        } else if let Err(error) = fs::remove_file(&path) {
            reject_if!(error.kind() != std::io::ErrorKind::NotFound =>
                "could not remove stale {name} ({error})");
        }
    }
    Ok(())
}

/// Writes `delivery.json` and the digests of the assets the app launches from
/// (`delivery-assets.json`): `hello.plan` (or an origin product's `origin.plan`), plus `app.ibc`
/// when the app bundles an `ibex3` carrier and `launch.exls` when the plan has launch rows.
pub(super) fn write_bundle(
    bundle: &Path,
    canonical: Option<&[u8]>,
    origin: Option<&origin::Origin>,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let (name, plan, exls) = match origin {
        Some(origin) => (origin_product::RESOURCE, origin.envelope.as_slice(), None),
        None => ("hello.plan", plan, exls),
    };
    record(bundle, canonical, name, plan, ibc, exls)
}

pub fn record(
    bundle: &Path,
    canonical: Option<&[u8]>,
    name: &str,
    plan: &[u8],
    ibc: Option<&[u8]>,
    exls: Option<&[u8]>,
) -> Result<()> {
    let_or_return!(Some(canonical) = canonical => Ok(()));
    fs::write(bundle.join("delivery.json"), canonical)?;
    let blob = |bytes: &[u8]| exact_delivery::Blob {
        sha256: Sha256::digest(bytes).into(),
        bytes: bytes.len() as u64,
    };
    let mut map = BTreeMap::from([(name, blob(plan))]);
    for (name, bytes) in [("app.ibc", ibc), ("launch.exls", exls)] {
        if let Some(bytes) = bytes {
            map.insert(name, blob(bytes));
        }
    }
    let assets =
        serde_json::to_vec(&map).map_err(|e| format!("serialize delivery-assets.json: {e}"))?;
    fs::write(bundle.join("delivery-assets.json"), assets).map_err(Into::into)
}

/// Appends the delivery link unit beside the archive the app already selected, so delivery
/// adds only its own code and replaces nothing the app links (P9).
pub(super) fn link(args: &mut Vec<String>, delivery: bool, simulator: bool) -> Result<()> {
    if delivery {
        let archive = build_archive(catalogue::target(simulator), "delivery", None, false)?;
        args.push(archive.display().to_string());
    }
    Ok(())
}

/// Build the same delivery runtime on a non-UIKit Apple target.
pub fn target_archive(plan: &CoreArchivePlan) -> Result<PathBuf> {
    build_archive(&plan.target, "delivery", None, plan.development)
}

#[derive(Clone, Copy)]
pub(super) struct AccountArchive<'a> {
    pub catalogue: &'a str,
    pub archive: crate::selection::OriginArchive,
    pub origin: &'a origin::Origin,
    pub button_hints: bool,
    pub press_detail: bool,
    pub live_options: bool,
}

/// Builds the opt-in link unit `exact-apple-<unit>` (`delivery`, `auth` or `account-origin`)
/// as a static archive for `target` with the device recipe, through its wrapper snapshot like
/// every device archive. An hourly row builds it in the compiler directory it owns.
pub(super) fn build_archive(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
) -> Result<PathBuf> {
    let (cargo, args) = archive_command(target, unit, account, development)?;
    let library = format!("exact_apple_{}", unit.replace('-', "_"));
    core_product::run_archive(cargo, &args, &library)
        .map_err(|e| format!("exact-apple-{unit} build failed for {target}: {e}").into())
}

pub(super) fn archive_command(
    target: &str,
    unit: &str,
    account: Option<AccountArchive<'_>>,
    development: bool,
) -> Result<(std::process::Command, Vec<String>)> {
    let root = root();
    let package = format!("exact-apple-{unit}");
    let suffix: String = selected([
        (development, "-development"),
        (account.is_some_and(|a| a.press_detail), "-press-detail"),
        (account.is_some_and(|a| a.archive.localized), "-localized"),
    ])
    .collect();
    // The account archive publishes the scene. Its array IDs must match Scene.swift.
    let catalogue = account.map_or("rust", |a| a.catalogue);
    let name = format!("{catalogue}-{unit}{suffix}");
    let target_dir = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
        .map(|target| PathBuf::from(target).join(&name))
        .or_else(|| {
            std::env::var_os("EXACT_HOURLY_PRODUCTS")
                .map(|products| PathBuf::from(products).with_file_name(&name))
        })
        .unwrap_or_else(|| root.join("target/skelios").join(&name));
    let directory = target_dir.to_str().ok_or("the archive path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, &package);
    let mut flags = Vec::new();
    if let Some(account) = account {
        let app = account.origin;
        catalogue_flags(&mut flags, catalogue, app.account_images);
        flags.extend(cfgs([
            (account.button_hints, "exact_advisory"),
            (account.press_detail, "exact_press_detail"),
            (account.live_options, "exact_live_options"),
            (account.archive.localized, "exact_localized"),
        ]));
        let clipboard = app.account_clipboard;
        for feature in selected([
            (clipboard, "exact-apple-session/clipboard-writer"),
            (app.account_gestures, "exact-apple-session/gestures"),
            (app.account_files, "account-files"),
            (app.account_sources && !app.account_files, "app-sources"),
        ]) {
            args.extend(strings(&["--features", feature]));
        }
    }
    if development && !target.ends_with("-darwin") {
        flags.extend(["--cfg", IOS_DEVELOPMENT]);
    } else {
        flags.extend_from_slice(release_size_flags(target, development));
    }
    push_rustflags(&mut args, &flags);
    args.push("--message-format=json".into());
    let mut cargo = catalogue::device_cargo(&root, &target_dir, &mut args)?;
    if let Some(account) = account {
        origin_product::select_code(&mut cargo, account.archive);
    }
    Ok((cargo, args))
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../delivery/tests/common/mod.rs"]
mod signed;

#[cfg(test)]
#[path = "delivery_tests.rs"]
mod tests;
