//! App-owned, single-slice module interfaces (LLP 1172.008.003 D1–D3).
use super::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "../../packages/in-app-browser/src/identity.rs"]
pub mod browser;
#[path = "../../packages/media/src/identity.rs"]
pub mod media;
#[path = "../../packages/notifications/src/test_permission.rs"]
pub mod test_permission;

mod apple;
pub use apple::{
    apple_access, apple_provider, check_ios_background, ios_background_audio, ios_calls_requested,
    requests_background_audio, AppleAccess, AppleAccessError, AppleProvider,
};
pub mod install;
mod linux;
pub use linux::{linux_access, LinuxAccess};
mod parse;
mod release;
#[cfg(test)]
use release::release_for;
pub use release::{
    check_ios_calls, inspect, linux_providers, protocol_routes, release, release_record, Release,
};

/// URI scheme syntax (RFC 3986 §3.1). Each host checks which schemes it can handle.
pub fn valid_scheme(scheme: &str) -> bool {
    scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
}

/// A Kotlin package segment may need quoting even for a valid module slug.
pub fn kotlin_package(slug: &str) -> String {
    let ident = slug.replace('-', "_");
    format!("exact.local.{}", codegen::names::kotlin(&ident))
}
#[cfg(test)]
mod tests;

struct Interface {
    schema: ModuleSchema,
    origins: BTreeMap<String, String>,
    defaults: BTreeMap<String, BTreeMap<String, Value>>,
    push_line: Option<u32>,
}

#[path = "../../packages/maps/src/schema.rs"]
pub mod maps;
#[path = "../../packages/translation/src/schema.rs"]
pub mod translation;
pub use maps::PACKAGE_ID as MAPS;
pub const MAPS_PROVIDER: &str = "local/@exact/maps";

/// A stored plan may reach staging without source admission. An unbound browser
/// operation would otherwise disappear when the host selects local providers.
pub fn native_packages(plan: &exact_plan::Plan) -> Result<BTreeMap<&str, &str>, String> {
    let packages = plan.package_extensions();
    if packages.values().any(|id| *id == browser::PACKAGE_ID) {
        return Err(format!(
            "Use openBrowser from {} in a standalone app without collections.",
            browser::PACKAGE_ID
        ));
    }
    Ok(packages)
}

/// Both app-owned packages and linked standard providers use this namespace.
pub fn provider_ids(plan: &exact_plan::Plan) -> impl Iterator<Item = &str> {
    plan.package_extensions()
        .into_values()
        .filter(|id| id.starts_with("local/"))
}

pub const PUSH_REQUIREMENT: &str = "requires notifications.push";
pub const PUSH_REFUSAL: &str = "Push registration events for app-owned modules are deferred to 1.0. Remove `requires notifications.push` from the module. On iOS, call `subscribePush()` from `@exact/notifications` for one registration result.";

pub fn refuses_local_push(target: &str) -> bool {
    matches!(target, "ios" | "macos" | "android")
}

/// Map a local export to a host tag without collisions between hyphenated slugs.
pub fn view_tag(id: &str, declared: &str) -> String {
    if id == MAPS_PROVIDER {
        return format!("exact-{}", declared.to_ascii_lowercase());
    }
    let slug = id.strip_prefix("local/").unwrap_or(id);
    format!("local-s{}-{slug}-{declared}", slug.len())
}

pub fn slug(id: &str) -> Result<&str, String> {
    id.strip_prefix("local/")
        .filter(|s| s.split('-').all(is_slug))
        .ok_or_else(|| format!("invalid local module {id:?}, expected local/<lowercase-slug>"))
}

/// Whether an app grants its provider access to the session's temporary files.
pub fn permits_temporary_files(manifest: &Value, name: &str) -> bool {
    use exact_grants::{GrantSet, Operation};
    let path = "app:/tmp".to_owned();
    let access = match name {
        "fs.read" => Operation::FsRead { path },
        "fs.write" => Operation::FsWrite { path },
        _ => return false,
    };
    let mut lines = manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    lines
        .any(|line| !line.contains('\n') && GrantSet::parse(line).is_ok_and(|g| g.permits(&access)))
}

fn approved_capability<'a>(
    manifest: &Value,
    id: &str,
    grant: &'a GrantSpec,
) -> Result<&'a String, String> {
    let GrantSpec::Capability { name } = grant else {
        return Err(format!("{id} requires an unsupported scoped grant"));
    };
    if !manifest["grants"]
        .as_array()
        .is_some_and(|items| items.iter().any(|v| v == name))
    {
        return Err(format!(
            "Add {name} to app.json grants before selecting {id}"
        ));
    }
    Ok(name)
}

fn listed(manifest: &Value, id: &str) -> bool {
    match &manifest["packages"] {
        Value::Array(ids) => ids.iter().any(|v| v.as_str() == Some(id)),
        Value::Object(map) => map.contains_key(id),
        _ => false,
    }
}

fn child(base: &Path, name: &str) -> Result<PathBuf, String> {
    let next = base.join(name);
    let info = next
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", next.display()))?;
    if info.is_symlink() || !(info.is_dir() || info.is_file()) {
        return Err(format!(
            "{}: expected a regular file or directory inside the app",
            next.display()
        ));
    }
    Ok(next)
}

// A versioned Mac framework exposes its current contents through a fixed set of
// relative aliases. Walk the real version directories once and pin the alias
// destinations separately, even when two versions have identical bytes.
pub fn mac_framework_alias(path: &Path) -> Result<PathBuf, String> {
    let invalid = || format!("{}: invalid versioned framework alias", path.display());
    let dir = path.parent().ok_or_else(invalid)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let current = name == "Current" && dir.ends_with("Versions");
    let framework = if current {
        dir.parent().ok_or_else(invalid)?
    } else {
        dir
    };
    let stem = framework
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".framework"))
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    let versions = child(framework, "Versions")?;
    let version = versions
        .join("Current")
        .read_link()
        .map_err(|_| invalid())?;
    let key = version
        .to_str()
        .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(invalid)?;
    let physical = child(&versions, key)?;
    if !physical.is_dir() {
        return Err(invalid());
    }
    if current {
        return Ok(version);
    }
    if name != stem && !matches!(name, "Resources" | "Headers" | "PrivateHeaders" | "Modules") {
        return Err(invalid());
    }
    let alias = path.read_link().map_err(|_| invalid())?;
    if alias.as_os_str() != Path::new("Versions/Current").join(name).as_os_str()
        || child(&physical, name)?.is_file() != (name == stem)
    {
        return Err(invalid());
    }
    Ok(alias)
}

fn tree_inputs(
    dir: &Path,
    name: &str,
    consulted: &mut BTreeSet<PathBuf>,
    depth: u8,
    target: Target,
) -> Result<(), String> {
    let generated = match target {
        Target::Android => depth == 1 && matches!(name, "build" | ".gradle" | ".kotlin"),
        Target::Web => name == "node_modules",
        _ => matches!(name, ".build" | ".swiftpm"),
    };
    if name == ".git" || generated {
        return Ok(());
    }
    if depth >= 64 {
        return Err(format!(
            "provider input path is too deep under {}",
            dir.display()
        ));
    }
    let candidate = dir.join(name);
    if target == Target::Macos && matches!(depth, 3 | 4) && candidate.is_symlink() {
        let framework = if depth == 3 {
            dir
        } else {
            dir.parent().unwrap_or(dir)
        };
        if framework
            .parent()
            .is_some_and(|p| p.ends_with("macos/Frameworks/macosx"))
        {
            mac_framework_alias(&candidate)?;
            consulted.insert(candidate);
            return Ok(());
        }
    }
    let path = child(dir, name)?;
    if path.is_file() {
        consulted.insert(path);
        return Ok(());
    }
    for entry in path.read_dir().map_err(|e| e.to_string())? {
        let name = entry
            .map_err(|e| e.to_string())?
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 provider file")?;
        tree_inputs(&path, &name, consulted, depth + 1, target)?;
    }
    Ok(())
}

fn source_files(
    root: &Path,
    target: Target,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<Vec<String>, String> {
    let mut paths = provider_files(root, target, target.as_str(), consulted)?;
    if matches!(target, Target::Ios | Target::Macos) {
        paths.extend(provider_files(root, target, "apple", consulted)?);
        let mut names = BTreeSet::new();
        for source in &paths {
            if !names.insert(Path::new(source).file_name()) {
                return Err(format!(
                    "duplicate Swift filename {source:?} in shared and platform sources"
                ));
            }
        }
        let modules = root.parent().ok_or("missing modules directory")?;
        if !paths.is_empty() && modules.join("Package.resolved").exists() {
            consulted.insert(child(modules, "Package.resolved")?);
        }
    }
    paths.sort();
    Ok(paths)
}

fn provider_files(
    root: &Path,
    target: Target,
    folder: &str,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<Vec<String>, String> {
    if !root.join(folder).try_exists().map_err(|e| e.to_string())? {
        return Ok(vec![]);
    }
    let dir = child(root, folder)?;
    let mut paths = vec![];
    for entry in dir
        .read_dir()
        .map_err(|e| format!("{}: {e}", dir.display()))?
    {
        let file = entry.map_err(|e| e.to_string())?;
        let name = file
            .file_name()
            .into_string()
            .map_err(|_| "provider file name must be UTF-8")?;
        let pick = match target {
            Target::Web => matches!(name.as_str(), "index.js" | "index.mjs" | "index.ts"),
            Target::Android => name.ends_with(".kt"),
            Target::Linux if name == "lib.rs" => true,
            Target::Linux => {
                return Err(format!(
                    "{}: Linux providers take only lib.rs, found {name:?}",
                    dir.display()
                ));
            }
            Target::Windows | Target::Tvos => false,
            _ => name.ends_with(".swift"),
        };
        if (folder != "apple"
            && matches!(target, Target::Ios | Target::Macos)
            && matches!(
                name.as_str(),
                "SDK" | "Frameworks" | "Resources" | "Package.resolved"
            ))
            || target == Target::Web
            || (target == Target::Android && name == "SDK")
        {
            tree_inputs(&dir, &name, consulted, 0, target)?;
        }
        if target == Target::Android
            && (name == "AndroidManifest.xml" || name.ends_with(".aar") || name.ends_with(".jar"))
        {
            let path = child(&dir, &name)?;
            if !path.is_file() {
                return Err(format!("invalid Android input {name:?}"));
            }
            consulted.insert(path);
        }
        if pick {
            if !child(&dir, &name)?.is_file() || name.contains(['\n', '\r', '\\']) {
                return Err(format!("invalid provider source {name:?}"));
            }
            paths.push(format!("{folder}/{name}"));
        }
    }
    if target == Target::Web && paths.len() > 1 {
        return Err(format!("{}: select one web entry file", dir.display()));
    }
    Ok(paths)
}

fn add_sources(
    root: &Path,
    targets: &[Target],
    schema: &mut ModuleSchema,
    consulted: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let provider = &mut schema.providers[0];
    for target in Target::ALL {
        let mut refusal = None;
        // A declaration lists every host. Preserve a broken adapter's
        // diagnostic there until the corresponding target is selected.
        let files = if targets.contains(&target) {
            match apple::check_background_requirements(&schema.slices[0].grants, target)
                .and_then(|_| source_files(root, target, consulted))
            {
                Ok(files) => files,
                Err(reason) if targets.len() > 1 => {
                    refusal = Some(reason);
                    vec![]
                }
                Err(reason) => return Err(reason),
            }
        } else {
            vec![]
        };
        let binding = files.first().cloned();
        let supported = binding.is_some();
        provider.targets.push(TargetSupport {
            target,
            supported,
            min_os: None,
            binding,
            refusal_reason: refusal.or_else(|| {
                (!supported).then(|| {
                    format!(
                        "{} needs a {} implementation under modules/{}/{}/",
                        schema.package_id,
                        target.as_str(),
                        &schema.package_id[6..],
                        target.as_str()
                    )
                })
            }),
            predicates: vec![],
            receipt_class: ReceiptClass::Unattended,
        });
        if supported {
            provider.default_for_targets.push(target);
            consulted.extend(files.iter().map(|name| root.join(name)));
            schema.slices[0]
                .contributions
                .push(BundleContribution::AdapterSources {
                    target,
                    paths: files,
                });
        }
    }
    Ok(())
}

struct Workspace {
    app: PathBuf,
    manifest: Value,
    stack: Vec<String>,
    consulted: BTreeSet<PathBuf>,
    cache: BTreeMap<String, Interface>,
}

fn references<'a>(ty: &'a TypeRef, out: &mut Vec<&'a str>) {
    match ty {
        TypeRef::Named { name } => out.push(name),
        TypeRef::List { item, .. } => references(item, out),
        TypeRef::Option { inner } => references(inner, out),
        _ => (),
    }
}

fn import_shapes(dst: &mut Interface, src: &Interface, name: &str) -> Result<(), String> {
    let mut todo = vec![name];
    let mut seen = BTreeSet::new();
    while let Some(n) = todo.pop() {
        if !seen.insert(n) {
            continue;
        }
        let shape = src
            .schema
            .shapes
            .iter()
            .find(|s| s.name == n)
            .ok_or_else(|| format!("{} exports no type {n}", src.schema.package_id))?;
        let origin = src.origins.get(n).unwrap_or(&src.schema.package_id);
        if let Some(existing) = dst.schema.shapes.iter().find(|s| s.name == n) {
            if existing != shape || dst.origins.get(n) != Some(origin) {
                return Err(format!("ambiguous type {n}"));
            }
        } else {
            dst.schema.shapes.push(shape.clone());
            dst.origins.insert(n.to_owned(), origin.clone());
        }
        for f in &shape.fields {
            references(&f.ty, &mut todo)
        }
    }
    Ok(())
}

impl Workspace {
    fn read(app: &Path, id: &str) -> Result<(Interface, Vec<PathBuf>), String> {
        Self::read_inputs(app, id, &Target::ALL)
    }
    fn read_inputs(
        app: &Path,
        id: &str,
        targets: &[Target],
    ) -> Result<(Interface, Vec<PathBuf>), String> {
        let app = app.canonicalize().map_err(|e| e.to_string())?;
        let file = child(&app, "app.json")?;
        let manifest = serde_json::from_slice(&fs::read(&file).map_err(|e| e.to_string())?)
            .map_err(|e| format!("app.json: {e}"))?;
        let mut ws = Workspace {
            app,
            manifest,
            stack: vec![],
            consulted: BTreeSet::new(),
            cache: BTreeMap::new(),
        };
        ws.visit(id)?;
        let mut unit = ws.cache.remove(id).unwrap();
        let slug = slug(id)?;
        let root = ws.app.join("modules").join(slug);
        if let (Some(line), [target]) = (unit.push_line, targets) {
            if refuses_local_push(target.as_str()) {
                return Err(format!(
                    "modules/{slug}/module.contract:{line}:3: {PUSH_REFUSAL}"
                ));
            }
        }
        if !targets.is_empty() {
            unit.schema.providers[0].targets.clear();
            add_sources(&root, targets, &mut unit.schema, &mut ws.consulted)?;
        }
        unit.schema.validate().map_err(|errors| {
            format!("{}: {}", root.join("module.contract").display(), errors[0])
        })?;
        Ok((unit, ws.consulted.into_iter().collect()))
    }

    fn visit(&mut self, id: &str) -> Result<(), String> {
        if self.cache.contains_key(id) {
            return Ok(());
        }
        let slug = slug(id)?;
        if !listed(&self.manifest, id) {
            return Err(format!("app.json: add {id} to packages"));
        }
        if self.stack.iter().any(|p| p == id) {
            return Err(format!(
                "module import cycle: {} -> {id}",
                self.stack.join(" -> ")
            ));
        }
        if self.stack.len() >= 64 {
            return Err("module type import depth exceeds 64".into());
        }
        self.stack.push(id.to_string());
        let root = child(&child(&self.app, "modules")?, slug)?;
        let file = child(&root, "module.contract")?;
        self.consulted.insert(file.clone());
        let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let (mut unit, uses) =
            parse::read(&text, id).map_err(|e| format!("{}: {e}", file.display()))?;
        for import in uses {
            self.visit(&import.path)?;
            let other = &self.cache[&import.path];
            for n in import.names {
                if n.alias.is_some() {
                    return Err(format!(
                        "{}: use the original type name {}",
                        file.display(),
                        n.name
                    ));
                }
                import_shapes(&mut unit, other, &n.name)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
            }
        }
        for target in Target::ALL {
            unit.schema.providers[0].targets.push(TargetSupport {
                target,
                supported: false,
                min_os: None,
                binding: None,
                refusal_reason: Some("interface only".into()),
                predicates: vec![],
                receipt_class: ReceiptClass::Unattended,
            });
        }
        unit.schema
            .validate()
            .map_err(|errors| format!("{}: {}", file.display(), errors[0]))?;
        self.stack.pop();
        self.cache.insert(id.into(), unit);
        Ok(())
    }
}

/// Read and validate types and exports independently of the installed SDKs.
pub fn interface(app: &Path, package_id: &str) -> Result<ModuleSchema, String> {
    Workspace::read_inputs(app, package_id, &[]).map(|(unit, _)| unit.schema)
}

/// Public compiler declaration. Provider source is compiled separately by its target.
pub fn declaration(app: &Path, package_id: &str) -> Result<String, String> {
    let (unit, _) = Workspace::read(app, package_id)?;
    let mut doc: Value = serde_json::from_str(&export::export_declaration_json(&unit.schema)?)
        .map_err(|e| e.to_string())?;
    doc["shapeOrigins"] = serde_json::json!(unit.origins);
    if let Some(line) = unit.push_line {
        doc["pushRequirementLine"] = line.into();
    }
    for (tag, props) in unit.defaults {
        doc["views"][tag]["defaults"] = serde_json::json!(props);
    }
    for v in &unit.schema.published_values {
        doc["publishedValues"][&v.name] = serde_json::json!(v);
    }
    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

/// Includes the imported interfaces even for type-only dependencies.
pub fn inputs(app: &Path, package_id: &str) -> Result<Vec<PathBuf>, String> {
    Workspace::read(app, package_id).map(|(_, files)| files)
}

/// Only the app root can authorize a selected Android library.
pub fn android_manifest(app: &Path) -> Result<Option<Vec<u8>>, String> {
    if !app
        .join("android/AndroidManifest.xml")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let file = child(&child(app, "android")?, "AndroidManifest.xml")?;
    fs::read(file).map(Some).map_err(|e| e.to_string())
}

/// Record only permissions explicitly approved by the app, before manifest merging.
pub fn android_permissions(
    app: &Path,
    schema: &mut ModuleSchema,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    let names = approved_android_permissions(app, &schema.package_id, requests)?;
    let slice = schema
        .slices
        .first_mut()
        .ok_or("missing app capability slice")?;
    for name in &names {
        let contribution = BundleContribution::AndroidPermission { name: name.clone() };
        if !slice.contributions.contains(&contribution) {
            slice.contributions.push(contribution);
        }
    }
    Ok(names)
}

pub fn approved_android_permissions(
    app: &Path,
    owner: &str,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let file = child(app, "app.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| format!("app.json: {e}"))?;
    let allowed = manifest["android"]["permissions"].as_array();
    let mut missing = Vec::new();
    let mut names = BTreeSet::new();
    for (name, source) in requests {
        if name.is_empty() || !allowed.is_some_and(|a| a.iter().any(|v| v.as_str() == Some(name))) {
            missing.push(format!(
                "{owner} -> {source}: missing approval for {name}. Approve it in app.json android.permissions or use a library without it."
            ));
        }
        names.insert(name.clone());
    }
    if !missing.is_empty() {
        return Err(missing.join("\n"));
    }
    Ok(names.into_iter().collect())
}

pub fn load(app: &Path, package_id: &str, target: Target) -> Result<ModuleSchema, String> {
    let (unit, _) = Workspace::read_inputs(app, package_id, &[target])?;
    let support = unit.schema.providers[0]
        .targets
        .iter()
        .find(|t| t.target == target)
        .unwrap();
    if let Some(reason) = support.refusal_for_slice("core") {
        return Err(reason);
    }
    Ok(unit.schema)
}

pub const WEB_VAPID: &str = "web.vapidPublicKey";
pub const VAPID_FORMAT: &str =
    "an uncompressed 65-byte P-256 public key encoded as unpadded base64url";
pub const PUSH_EVENTS: &str = "pushEvents";

/// The uncompressed P-256 point is 65 bytes starting with 04. Check the
/// base64url prefix and unused final bits. The browser checks the point.
pub fn vapid_encoding(key: &str) -> bool {
    key.len() == 87
        && matches!(key.as_bytes(), [b'B', b'A'..=b'P', ..])
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && b"AEIMQUYcgkosw048".contains(&key.as_bytes()[86])
}

pub const NOTIFICATIONS: &str = "@exact/notifications";
const SCHEDULE: &str = "scheduleLocal";
const SUBSCRIBE: &str = "subscribePush";
const UNSUBSCRIBE: &str = "unsubscribePush";

/// A scoped name after `local/` is reserved for a linked provider.
/// It cannot collide with an app-owned slug. Keep the declaration identity
/// for target checks and exclude the provider from app source discovery.
pub fn provider_interface(id: &str) -> &str {
    match id.strip_prefix("local/") {
        Some(
            name @ (media::PACKAGE_ID
            | NOTIFICATIONS
            | MAPS
            | browser::PACKAGE_ID
            | translation::PACKAGE_ID),
        ) => name,
        _ => id,
    }
}

pub fn app_owned(id: &str) -> bool {
    provider_interface(id).starts_with("local/")
}

/// Declared operation and package ID for calls that require a standalone Apple provider.
/// Collection plans retain the public ID. Bound calls use the local provider namespace.
pub fn standalone_apple_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = (&str, &str)> {
    plan.modules.iter().filter_map(|m| {
        let id = plan.str(m.package);
        let name = plan.str(m.declared);
        match provider_interface(id) {
            browser::PACKAGE_ID | translation::PACKAGE_ID => Some((name, id)),
            media::PACKAGE_ID if media::VIDEO_CALLS.contains(&name) => Some((name, id)),
            _ => None,
        }
    })
}

/// The refusal of each such call, with the remedy for other iOS products.
pub fn standalone_ios_refusals(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = (String, String)> + '_ {
    standalone_apple_calls(plan).map(|(name, id)| {
        (
            format!(
                "{name} from {} requires a standalone UIKit app",
                provider_interface(id)
            ),
            format!("Use {name} without collections, Canvas drawers or worlds."),
        )
    })
}

pub fn bind_native_calls(file: &mut contract_syntax::File, target: &str) {
    let ios = target == "ios";
    for m in &mut file.modules {
        let Some((slice, _)) = m
            .request
            .strip_prefix("schema:")
            .and_then(|s| s.split_once(':'))
        else {
            continue;
        };
        let linked = match (m.package.as_str(), slice, m.declared.as_str()) {
            (media::PACKAGE_ID, media::VIDEO, name) => ios && media::VIDEO_CALLS.contains(&name),
            (media::PACKAGE_ID, media::AUDIO, media::START | media::STOP | media::LEVEL)
            | (browser::PACKAGE_ID, browser::CORE, browser::OPEN) => {
                matches!(target, "ios" | "macos" | "android")
            }
            (translation::PACKAGE_ID, _, _) => matches!(target, "ios" | "macos"),
            (NOTIFICATIONS, "local", SCHEDULE) => matches!(target, "ios" | "macos" | "linux"),
            (NOTIFICATIONS, "push", SUBSCRIBE | UNSUBSCRIBE) => ios,
            _ => false,
        };
        if linked {
            m.package.insert_str(0, "local/");
        }
    }
}

pub fn browser_provider(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema,
        &[(browser::CORE, &[browser::OPEN])],
        include_bytes!("../../registry/declarations/in-app-browser.json"),
    )
}

pub fn recording_schema(
    plan: &exact_plan::Plan,
    id: &str,
    schema: ModuleSchema,
    target: Target,
) -> Result<ModuleSchema, String> {
    let mut allowed: Vec<(&str, &[&str])> =
        vec![(media::AUDIO, &[media::START, media::STOP, media::LEVEL])];
    if target == Target::Ios {
        allowed.push((media::VIDEO, media::VIDEO_CALLS));
    }
    linked_slice(
        plan,
        id,
        schema,
        &allowed,
        include_bytes!("../../registry/declarations/media.json"),
    )
}

/// Verify the declaration before generating a decoder. A stored plan can only
/// link operations from the selected slice of the installed package.
fn linked_slice(
    plan: &exact_plan::Plan,
    id: &str,
    mut schema: ModuleSchema,
    allowed: &[(&str, &[&str])],
    declaration: &[u8],
) -> Result<ModuleSchema, String> {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(declaration);
    let mut selected = BTreeSet::new();
    let mut streams = BTreeSet::new();
    for row in plan.modules.iter().filter(|m| plan.str(m.package) == id) {
        let Some(&(slice, _)) = allowed
            .iter()
            .find(|(_, names)| names.contains(&plan.str(row.declared)))
        else {
            return Err(format!(
                "{id} has no provider for {}",
                plan.str(row.declared)
            ));
        };
        let name = plan.str(row.declared);
        let live = schema
            .streams
            .iter()
            .any(|s| s.slice == slice && s.name == name);
        if live {
            streams.insert(name);
        }
        if row.send == live
            || row.live != live
            || plan.str(row.request) != format!("schema:{slice}:{digest:x}")
        {
            return Err(format!("Recompile {id} with the installed {slice} schema"));
        }
        selected.insert(slice);
    }
    schema.slices.retain(|s| selected.contains(s.name.as_str()));
    schema.operations.retain(|op| {
        selected.contains(op.slice.as_str())
            && allowed
                .iter()
                .any(|(slice, names)| *slice == op.slice && names.contains(&op.name.as_str()))
    });
    if schema.slices.is_empty() {
        return Err(format!("No linked operations in {id}"));
    }
    schema.streams.retain(|s| streams.contains(s.name.as_str()));
    schema.views.clear();
    Ok(schema)
}
