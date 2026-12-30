//! A query worker travels beside one plan. Its digest detects mixed products (LLP 1231.000 D28).
use super::*;
use std::collections::BTreeMap;

pub const FILE: &str = "app.queries";

/// Ends the protocol of a presenter that keeps secrets for live queries.
pub const SECRETS: &str = "+secrets";

pub const SECRETS_REPAIR: &str = "This presenter was built without kept secrets for Rust queries. Install it again with the `query-secrets` Cargo feature.";

/// The grants of the app's data crate that its presenter serves, one a line.
pub fn grants(app: &App) -> &str {
    receipt(app).map_or("", |r| &r.grants)
}

pub fn keeps_secrets(app: &App) -> bool {
    grants(app)
        .lines()
        .any(|line| line.starts_with("secret.keep "))
}

/// Ends the protocol of a presenter that keeps files for live queries.
pub const FILES: &str = "+files";

pub const FILES_REPAIR: &str = "This presenter was built without files for Rust queries. Install it again with the `query-files` Cargo feature.";

pub fn keeps_files(app: &App) -> bool {
    grants(app).lines().any(|line| line.starts_with("fs."))
}

pub fn receipt(app: &App) -> Option<&Receipt> {
    match &app.payload {
        Some(Payload::Queries(r)) => Some(r),
        #[cfg(feature = "providers")]
        Some(Payload::Providers(data)) => data.queries.as_ref(),
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(_, r)) => Some(r),
        _ => None,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub package: String,
    digest: Option<[u8; 32]>,
    /// The SHA-256 of the app's `Cargo.lock`. Absent when the SDK pins every crate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_lock: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    grants: String,
    #[cfg(all(feature = "signed-updates", feature = "drawing-activities"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) native: Option<Box<delivery::linked::Native>>,
    #[cfg(all(feature = "signed-live", feature = "drawing-activities"))]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) live_drawing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) installed: Option<delivery::Identity>,
    #[cfg(feature = "drawing-activities")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) drawing: Option<Box<activity::Drawing>>,
    #[cfg(feature = "page-activities")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) page: Option<Box<page::Files>>,
}

/// Name the lock and the grants before the worker is sealed.
pub fn pin(app: &mut App, lock: Option<String>, grants: String) {
    match &mut app.payload {
        Some(Payload::Queries(r)) => (r.app_lock, r.grants) = (lock, grants),
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(_, r)) => r.app_lock = lock,
        #[cfg(feature = "providers")]
        Some(Payload::Providers(data)) => {
            if let Some(r) = &mut data.queries {
                (r.app_lock, r.grants) = (lock, grants);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "page-activities")]
pub fn drawing(app: &App) -> Option<(&activity::Drawing, bool)> {
    let r = receipt(app)?;
    Some((r.drawing.as_deref()?, r.page.is_some()))
}

pub(super) fn provider(_plan: &Plan) -> Provider {
    #[cfg(feature = "query-clock")]
    if services::needs_clock(_plan) {
        return Provider::TimedQueries;
    }
    Provider::Queries
}

/// What draws the canvases of an app with a query worker.
pub(super) enum Drawers<'a> {
    /// The presenter links each by its name and the number of its arguments.
    Linked(&'a [(String, usize)]),
    /// The library of the app's own types, whose names [`surfaces::admit`] checks.
    Library,
}
impl Drawers<'_> {
    fn of(surfaces: Option<&surfaces::Surfaces>) -> Self {
        surfaces.map_or(Self::Linked(&[]), |_| Self::Library)
    }
}

/// Each surface has one locally linked provider. Installed query products have none.
pub fn drawing_services(p: &Plan, providers: &[(String, usize)]) -> Result<(), String> {
    services(p, Drawers::Linked(providers), false, false, None)
}

/// A drawing presenter with a page also checks the files before opening the query worker.
pub fn drawing_bundle(p: &Plan, providers: &[(String, usize)]) -> Result<(), String> {
    exact_core_link::reader::bundled_entry(p)?;
    services(p, Drawers::Linked(providers), true, false, None)
}

pub(super) fn services(
    p: &Plan,
    drawers: Drawers,
    bundled_page: bool,
    activities: bool,
    identity: Option<&delivery::Identity>,
) -> Result<(), String> {
    check_services(p, drawers, bundled_page, activities, identity, false)
}

pub(super) fn check_services(
    p: &Plan,
    drawers: Drawers,
    bundled_page: bool,
    activities: bool,
    identity: Option<&delivery::Identity>,
    live_drawing: bool,
) -> Result<(), String> {
    let clock = cfg!(feature = "query-clock");
    let mut missing = if live_drawing {
        delivery::unavailable_fields(p, identity, clock)?
    } else {
        delivery::unavailable(p, identity, clock)?
    };
    for row in &p.sources {
        let name = p.str(row.name);
        #[cfg(feature = "activity-queries")]
        if activities && activity::is_send(name) {
            continue;
        }
        if exact_plan::host_owned_source(name)
            && !matches!(name, "exactViewport" | "exactGeometry" | exact_plan::FRAMES)
            && !(name == "exactSurface" && matches!(drawers, Drawers::Library))
            && !delivery::status(name, clock)
        {
            missing.insert(name);
        }
    }
    if let Drawers::Linked(providers) = drawers {
        // A drawing observes only a focused editor's own keys.
        if !providers.is_empty()
            && p.nodes.iter().any(|node| {
                node.node_type != NodeType::TextInput as u8
                    && exact_core_plan::handles(p, &node, exact_plan::EventKind::Key)
            })
        {
            return Err(presenter::KEYDOWN_REFUSAL.into());
        }
        if !providers.is_empty() && exact_core_plan::plan_reads_orientation(p) {
            return Err(presenter::TURN_REFUSAL.into());
        }
        let mut arities = BTreeMap::new();
        for (name, arity) in providers {
            if arities.insert(name.as_str(), *arity).is_some() {
                return Err(format!("duplicate provider for canvas surface {name}"));
            }
        }
        if p.surfaces
            .iter()
            .any(|row| arities.get(p.str(row.name)) != Some(&(row.args.len as usize)))
        {
            missing.insert("drawing surfaces");
        }
    }
    if !bundled_page && exact_core_link::reader::selected(p) {
        missing.insert("embedded document");
    }
    if !p.fetches.is_empty() {
        missing.insert("HTTP");
    }
    if !p.modules.is_empty() {
        missing.insert("module calls");
    }
    if !activities && !p.mutations.is_empty() {
        missing.insert("mutations");
    }
    if !missing.is_empty() {
        return Err(format!(
            "Linux live Rust queries also need support for {}",
            missing.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let queries = exact_core_plan::app_sources(p);
    if queries.is_empty()
        || queries
            .iter()
            .any(|name| !p.resources.iter().any(|row| p.str(row.source) == name))
    {
        return Err("Linux live Rust expects declared resource queries".into());
    }
    Ok(())
}

pub(super) fn validate(app: &App, p: &Plan, r: &Receipt) -> Result<(), String> {
    if app.world.is_some()
        || app.regions.is_some()
        || app.workspace.is_some()
        || r.package.is_empty()
    {
        return Err("Linux live Rust requires one declared module".into());
    }
    let drawers = Drawers::of(app.surfaces.as_ref());
    services(p, drawers, false, false, r.installed.as_ref())
}

pub fn describe(root: &Path, p: &Plan, dev: bool, package: &str) -> Result<App, Refusals> {
    product(root, p, dev, package, None)
}

pub fn product(
    root: &Path,
    p: &Plan,
    dev: bool,
    package: &str,
    release: Option<delivery::Release<'_>>,
) -> Result<App, Refusals> {
    let installed = delivery::read(root, p, release)?;
    let surfaces = surfaces::Surfaces::declared(&manifest(root)?, p);
    let drawers = Drawers::of(surfaces.as_ref());
    services(p, drawers, false, false, installed.as_ref())?;
    let payload = Payload::Queries(Receipt::new(package, installed));
    super::describe_inner(root, p, dev, Some(payload))
}

fn fingerprint(
    file: &Path,
    provider: Provider,
    body: &[u8],
    receipt: &Receipt,
) -> Result<[u8; 32], String> {
    let mut worker = fs::File::open(file).map_err(|e| format!("open {FILE}: {e}"))?;
    let mut hash = Sha256::new();
    hash.update(provider.protocol());
    hash.update(Sha256::digest(receipt.package.as_bytes()));
    if let Some(lock) = &receipt.app_lock {
        hash.update(b"app-lock-v1");
        hash.update(Sha256::digest(lock));
    }
    if !receipt.grants.is_empty() {
        hash.update(b"grants-v1");
        hash.update(Sha256::digest(&receipt.grants));
    }
    if let Some(identity) = &receipt.installed {
        hash.update(Sha256::digest(
            serde_json::to_vec(identity).map_err(|e| e.to_string())?,
        ));
    }
    #[cfg(feature = "drawing-activities")]
    if let Some(drawing) = &receipt.drawing {
        hash.update(Sha256::digest(
            serde_json::to_vec(drawing).map_err(|e| e.to_string())?,
        ));
    }
    #[cfg(feature = "page-activities")]
    if let Some(page) = &receipt.page {
        hash.update(b"bundled-page-v1");
        hash.update(Sha256::digest(
            serde_json::to_vec(page).map_err(|e| e.to_string())?,
        ));
    }
    hash.update(Sha256::digest(body));
    let n = std::io::copy(&mut worker, &mut hash).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("empty Linux Rust worker".into());
    }
    Ok(hash.finalize().into())
}

impl Receipt {
    pub fn new(package: &str, installed: Option<delivery::Identity>) -> Self {
        Self {
            package: package.to_owned(),
            digest: None,
            app_lock: None,
            grants: String::new(),
            #[cfg(all(feature = "signed-updates", feature = "drawing-activities"))]
            native: None,
            #[cfg(all(feature = "signed-live", feature = "drawing-activities"))]
            live_drawing: false,
            installed,
            #[cfg(feature = "drawing-activities")]
            drawing: None,
            #[cfg(feature = "page-activities")]
            page: None,
        }
    }

    pub(super) fn write(&self, out: &mut Vec<u8>) -> Result<(), String> {
        if self.digest.is_none() && !self.linked() {
            return Err("unbound Linux query worker".into());
        }
        #[cfg(feature = "page-activities")]
        let start = out.len();
        serde_json::to_writer(&mut *out, self).map_err(|e| e.to_string())?;
        #[cfg(feature = "page-activities")]
        if self.page.is_some() && out.len() - start > page::RECEIPT_LIMIT {
            return Err("Linux bundled page receipt is too large".into());
        }
        out.push(b'\n');
        Ok(())
    }

    pub(super) fn live_drawing(&self) -> bool {
        #[cfg(all(feature = "signed-live", feature = "drawing-activities"))]
        return self.live_drawing;
        #[cfg(not(all(feature = "signed-live", feature = "drawing-activities")))]
        false
    }

    fn linked(&self) -> bool {
        #[cfg(all(feature = "signed-updates", feature = "drawing-activities"))]
        return self.native.is_some();
        #[cfg(not(all(feature = "signed-updates", feature = "drawing-activities")))]
        false
    }

    pub(super) fn read<'a>(
        bytes: &'a [u8],
        file: &Path,
        presenter: Provider,
    ) -> Result<(Self, &'a [u8]), String> {
        let (r, body) = Self::parse(bytes, presenter)?;
        r.verify(body, file, presenter)?;
        Ok((r, body))
    }

    fn verify(&self, body: &[u8], file: &Path, presenter: Provider) -> Result<(), String> {
        if self.linked()
            || self.live_drawing()
            || self.digest != Some(fingerprint(file, presenter, body, self)?)
        {
            return Err("Linux query worker and plan do not match".into());
        }
        Ok(())
    }

    pub(super) fn parse(
        bytes: &[u8],
        #[cfg_attr(not(feature = "page-activities"), allow(unused_variables))] presenter: Provider,
    ) -> Result<(Self, &[u8]), String> {
        let split = bytes
            .iter()
            .position(|&b| b == b'\n')
            .ok_or("missing query plan")?;
        #[cfg(feature = "page-activities")]
        if presenter == Provider::DrawingActivities && split > page::RECEIPT_LIMIT {
            return Err("Linux bundled page receipt is too large".into());
        }
        let r: Self = serde_json::from_slice(&bytes[..split]).map_err(|e| e.to_string())?;
        #[cfg(feature = "page-activities")]
        if r.page.is_some() && presenter != Provider::DrawingActivities {
            return Err("a bundled page needs the Linux drawing presenter".into());
        }
        #[cfg(feature = "drawing-activities")]
        if r.drawing.is_some() != (presenter == Provider::DrawingActivities) {
            return Err("drawing roster does not match the Linux presenter".into());
        }
        let body = &bytes[split + 1..];
        if r.package.is_empty() || (r.linked() && r.digest.is_some()) {
            return Err("Invalid Linux query worker receipt".into());
        }
        Ok((r, body))
    }
}

pub fn seal(app: &mut App, plan: &Plan, file: &Path) -> Result<(), String> {
    let presenter = app.provider(plan);
    let (r, body) = match &mut app.payload {
        Some(Payload::Queries(r)) => (r, plan.encode()),
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(entry, r)) => {
            let mut body = Vec::new();
            activity::encode(&mut body, entry, plan)?;
            (r, body)
        }
        #[cfg(feature = "providers")]
        Some(Payload::Providers(data)) => {
            let r = data.queries.as_mut().ok_or("missing query provider")?;
            (r, plan.encode())
        }
        _ => return Err("missing query provider".into()),
    };
    r.digest = Some(fingerprint(file, presenter, &body, r)?);
    Ok(())
}

/// Whether `app`, which links native modules or the clipboard, answers its other sources with
/// the worker in `file`. A worker of another build is refused.
#[cfg(feature = "providers")]
pub fn beside_modules(app: &App, plan: &Plan, file: &Path) -> Result<bool, String> {
    let Some(receipt) = receipt(app) else {
        return Ok(false);
    };
    receipt.verify(&plan.encode(), file, Provider::Providers)?;
    Ok(true)
}

pub(super) fn encode(out: &mut Vec<u8>, r: &Receipt, p: &Plan) -> Result<(), String> {
    r.write(out)?;
    out.extend(p.encode());
    Ok(())
}

pub fn decode(bytes: &[u8], file: &Path, presenter: Provider) -> Result<(App, Plan), String> {
    let (mut header, body) = unpack(bytes)?;
    // `validate_header` compares what `package_protocol` adds with the plan.
    if !header.protocol.starts_with(&presenter.protocol()) {
        return Err("expected Linux query presenter".into());
    }
    let (r, body) = Receipt::read(body, file, presenter)?;
    let p = Plan::decode(body).map_err(|e| format!("{e:?}"))?;
    header.app.payload = Some(Payload::Queries(r));
    Ok((validate_header::<false, true>(header, &p)?, p))
}
