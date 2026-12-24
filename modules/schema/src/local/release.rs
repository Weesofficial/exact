//! Native update authority stored inside each signed artifact (LLP 1172.008.003 D6).
use super::*;
use crate::closure::{
    check_ota_containment, solve_closure, AppModulePlan, ArtifactKind, ArtifactPlan,
    ArtifactSurfaceSet, EmbedMode,
};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub target: Target,
    pub surface: ArtifactSurfaceSet,
    pub grants: BTreeSet<GrantSpec>,
    pub implementations: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub swift_pins: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub protocol_routes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_audio: bool,
}

impl Release {
    pub const CAPABILITY_PREFIX: &'static str = "exact.module.v1.";

    /// Delivery compares sets, so hash each requirement separately. Removing a
    /// package drops its requirements without changing the remaining identities.
    pub fn delivery_capabilities(&self) -> BTreeSet<String> {
        let mut capabilities = BTreeSet::new();
        let mut add = |kind: &str, value: serde_json::Value| {
            let encoded = serde_json::json!([
                self.target,
                self.surface.artifact_kind,
                self.surface.artifact_id,
                kind,
                value
            ]);
            capabilities.insert(format!(
                "{}{:x}",
                Self::CAPABILITY_PREFIX,
                Sha256::digest(encoded.to_string())
            ));
        };
        for entry in &self.surface.entries {
            add("entry", serde_json::json!(entry));
        }
        for item in &self.implementations {
            add("provider", serde_json::json!(item));
        }
        for grant in &self.grants {
            add("grant", serde_json::json!(grant));
        }
        if self.background_audio {
            add("UIBackgroundModes", serde_json::json!("audio"));
        }
        for item in &self.protocol_routes {
            add("route", serde_json::json!(item));
        }
        for item in &self.swift_pins {
            add("pin", serde_json::json!(item));
        }
        capabilities
    }

    /// A candidate can drop a package or use a public sibling. Native changes
    /// always require a fresh artifact, even with an unchanged public schema.
    pub fn check(&self, candidate: &Self) -> Result<(), String> {
        let id = &self.surface.artifact_id;
        if self.target == Target::Web {
            return Err("web providers require a new immutable publication".into());
        }
        if candidate.target != self.target {
            return Err(format!("{id}: target changed"));
        }
        check_ota_containment(
            std::slice::from_ref(&self.surface),
            std::slice::from_ref(&candidate.surface),
        )
        .map_err(|errors| format!("{id}: {}", errors[0].reason))?;
        if let Some(grant) = candidate.grants.difference(&self.grants).next() {
            return Err(format!("{id}: new grant {grant:?} requires a new binary"));
        }
        if candidate.background_audio && !self.background_audio {
            return Err(format!(
                "{id}: adding audio to host.ios.backgroundModes requires a new binary"
            ));
        }
        for (scheme, route) in &candidate.protocol_routes {
            if self.protocol_routes.get(scheme) != Some(route) {
                return Err(format!(
                    "{id}: changed protocol handler for {scheme} requires a new binary"
                ));
            }
        }
        for (identity, digest) in &candidate.swift_pins {
            if self.swift_pins.get(identity) != Some(digest) {
                return Err(format!(
                    "{id}: changed Swift dependency {identity} requires a new binary"
                ));
            }
        }
        for pkg in candidate
            .surface
            .entries
            .iter()
            .map(|e| &e.package_id)
            .chain(candidate.implementations.keys())
        {
            let hash = candidate
                .implementations
                .get(pkg)
                .ok_or_else(|| format!("{id}: no implementation for {pkg}"))?;
            if self.implementations.get(pkg) != Some(hash) {
                return Err(format!(
                    "{id}: changed {pkg} implementation requires a new binary"
                ));
            }
        }
        Ok(())
    }
}

/// App navigation owns cold entries. A scheme never chooses a pending
/// provider call. Distribution-only and browser roles require separate builds.
pub fn protocol_routes(app: &Path) -> Result<BTreeMap<String, String>, String> {
    routes(&read_manifest(app)?)
}

pub(super) fn read_manifest(app: &Path) -> Result<Value, String> {
    let path = app.join("app.json");
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&fs::read(child(app, "app.json")?).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn routes(manifest: &Value) -> Result<BTreeMap<String, String>, String> {
    let mut schemes = BTreeSet::new();
    let mut routes = BTreeMap::new();
    let Some(handlers) = manifest.get("protocol_handlers") else {
        return Ok(routes);
    };
    for (i, handler) in handlers
        .as_array()
        .ok_or("app.json protocol_handlers must be an array")?
        .iter()
        .enumerate()
    {
        let invalid = || {
            format!("app.json protocol_handlers[{i}]: use a unique scheme and an absolute app path with one %s")
        };
        let scheme = handler["protocol"]
            .as_str()
            .ok_or_else(invalid)?
            .to_ascii_lowercase();
        let url = handler["url"].as_str().ok_or_else(invalid)?;
        if !valid_scheme(&scheme)
            || !schemes.insert(scheme.clone())
            || !url.starts_with('/')
            || url.starts_with("//")
            || url.matches("%s").count() != 1
            || url.contains(['#', '\\', '\u{2028}', '\u{2029}'])
            || url.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        let archive_only = handler
            .get("distribution_only")
            .map(|v| v.as_bool().ok_or_else(invalid))
            .transpose()?
            .unwrap_or(false);
        if !archive_only && !matches!(scheme.as_str(), "http" | "https") {
            routes.insert(scheme, url.to_owned());
        }
    }
    Ok(routes)
}

fn implementation(
    app: &Path,
    id: &str,
    target: Target,
    files: Vec<PathBuf>,
) -> Result<String, String> {
    let mut digest = Sha256::new();
    let root = Path::new("modules").join(slug(id)?);
    let provider = root.join(target.as_str());
    let shared = root.join("apple");
    for file in files {
        let path = file.strip_prefix(app).map_err(|e| e.to_string())?;
        if !path.starts_with(&provider) && !(target.is_apple() && path.starts_with(&shared)) {
            continue;
        }
        let name = path
            .to_str()
            .ok_or("module path is not UTF-8")?
            .replace('\\', "/");
        digest.update((name.len() as u64).to_be_bytes());
        digest.update(name.as_bytes());
        if target == Target::Macos && file.is_symlink() {
            let link = mac_framework_alias(&file)?;
            digest.update(b"framework-alias\0");
            digest.update(Sha256::digest(link.as_os_str().as_encoded_bytes()));
        } else {
            let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            digest.update(Sha256::digest(bytes));
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

// SwiftPM locks the combined graph once. Dropping a library may remove
// its pins, but cannot change the identity or revision of any surviving pin.
fn swift_pins(app: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = child(&app.join("modules"), "Package.resolved")?;
    let doc: Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut pins = BTreeMap::new();
    for pin in doc["pins"]
        .as_array()
        .ok_or("Package.resolved: expected SwiftPM v2 or v3 pins")?
    {
        let id = pin["identity"]
            .as_str()
            .ok_or("missing Swift package identity")?;
        let digest =
            crate::digest::sha256_hex(&serde_json::to_vec(pin).map_err(|e| e.to_string())?);
        if pins.insert(id.to_lowercase(), digest).is_some() {
            return Err(format!("duplicate Swift pin {id}"));
        }
    }
    Ok(pins)
}

#[cfg(test)]
pub(super) fn release_for(
    app: &Path,
    target: Target,
    artifact: &str,
    packages: &[&str],
) -> Result<Release, String> {
    selected_release(app, target, artifact, packages, vec![])
}

type LinkedCalls = Vec<(ModuleSchema, BTreeMap<String, String>)>;

fn selected_release(
    app: &Path,
    target: Target,
    artifact: &str,
    packages: &[&str],
    providers: LinkedCalls,
) -> Result<Release, String> {
    let app = app.canonicalize().map_err(|e| e.to_string())?;
    let mut schemas = Vec::new();
    let mut implementations = BTreeMap::new();
    let mut slices = vec![];
    let manifest = read_manifest(&app)?;
    for (schema, digests) in providers {
        let id = &schema.package_id;
        for slice in &schema.slices {
            if target == Target::Linux {
                for grant in &slice.grants {
                    approved_capability(&manifest, id, grant)?;
                }
            }
            slices.push((id.clone(), slice.name.clone()));
        }
        implementations.extend(digests);
        schemas.push(schema);
    }
    let mut uses_swift_sdk = false;
    let mut protocol_routes = routes(&manifest)?;
    let approvals = if target == Target::Android && !packages.is_empty() {
        android_manifest(&app)?
    } else {
        None
    };
    let mut transport = None;
    let mut speech = None;
    for id in packages {
        if *id == MAPS_PROVIDER {
            let schema = maps::schema();
            implementations.insert(MAPS.into(), crate::digest::sha256_hex(maps::SWIFT));
            slices.push((MAPS.into(), schema.slices[0].name.clone()));
            schemas.push(schema);
            continue;
        }
        if !app_owned(id) {
            let name = provider_interface(id);
            if !implementations.contains_key(name) {
                return Err(format!(
                    "Select the Apple provider for {name} before recording its calls"
                ));
            }
            continue;
        }
        let (unit, files) = Workspace::read_inputs(&app, id, &[target])?;
        if target.is_apple() {
            let sdk = app
                .join("modules")
                .join(slug(id)?)
                .join(target.as_str())
                .join("SDK");
            uses_swift_sdk |= files.iter().any(|file| file.starts_with(&sdk));
        }
        let pkg = id.to_string();
        let mut implementation = implementation(&app, id, target, files)?;
        if let Some(xml) = &approvals {
            implementation = crate::digest::sha256_hex(&[implementation.as_bytes(), xml].concat());
        }
        let grants = &unit.schema.slices[0].grants;
        if target == Target::Linux && !grants.is_empty() {
            linux_access(&unit.schema)?;
            for grant in grants {
                approved_capability(&manifest, id, grant)?;
            }
        }
        if target.is_apple() && !grants.is_empty() {
            let approvals = apple_access(&app, id, target, grants).map_err(|e| e.message)?;
            let requires = |grant| approvals.names.iter().any(|name| name == grant);
            if requires(apple::CALLS) {
                if let Some(first) = transport.replace(id) {
                    return Err(format!("Both {first} and {id} require device.calls. Keep call handling in one iOS provider."));
                }
            } else if requires("speech.recognize") && requires("media.microphone") {
                speech = Some(id);
            }
            for scheme in &approvals.schemes {
                protocol_routes.remove(scheme);
            }
            let bytes =
                serde_json::to_vec(&(implementation, approvals)).map_err(|e| e.to_string())?;
            implementation = crate::digest::sha256_hex(&bytes);
        }
        let projection = serde_json::to_vec(&(implementation, unit.defaults, unit.origins))
            .map_err(|e| e.to_string())?;
        implementations.insert(pkg.clone(), crate::digest::sha256_hex(&projection));
        slices.push((pkg, "core".to_string()));
        schemas.push(unit.schema);
    }
    if let (Some(calls), Some(capture)) = (transport, speech) {
        return Err(format!("{capture} uses speech.recognize with the microphone and can replace the audio session for {calls}. Remove {capture} or the provider requiring device.calls."));
    }

    let background_audio = if target == Target::Ios {
        // `inspect` has the plan and refuses a request that nothing plays for.
        ios_background_audio(&manifest, [], true)?
    } else {
        false
    };
    let swift_pins = if uses_swift_sdk && app.join("modules/Package.resolved").exists() {
        swift_pins(&app)?
    } else {
        BTreeMap::new()
    };
    let plan = AppModulePlan {
        app_id: artifact.into(),
        target,
        profile: DistributionProfile::Direct,
        embed_mode: EmbedMode::Standalone,
        selected_providers: Default::default(),
        config_values: Default::default(),
        acknowledged_privileged: Default::default(),
        artifacts: vec![ArtifactPlan {
            kind: ArtifactKind::MainExecutable,
            id: artifact.into(),
            reached_symbols: vec![],
            link_ahead_slices: slices,
            opted_in_activation_roots: vec![],
        }],
    };
    let mut result =
        solve_closure(&schemas.iter().collect::<Vec<_>>(), &plan).map_err(|e| e[0].to_string())?;
    if target == Target::Ios {
        check_ios_background(&manifest, &result.grants)?;
    }
    let surface = result
        .artifact_surfaces
        .pop()
        .ok_or("missing app surface")?;
    Ok(Release {
        target,
        surface,
        grants: result.grants,
        implementations,
        swift_pins,
        protocol_routes,
        background_audio,
    })
}

fn recorded_providers(plan: &exact_plan::Plan, target: Target) -> impl Iterator<Item = &str> {
    provider_ids(plan).filter(move |id| target.is_apple() || *id == MAPS_PROVIDER || app_owned(id))
}

/// Admission decides which of these elements can play in the background.
fn plays_media(plan: &exact_plan::Plan) -> bool {
    let media = exact_schema::NodeType::Video as u8;
    plan.nodes.iter().any(|node| node.node_type == media)
}

/// No release record and no file for apps without a recorded provider.
pub fn release(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
) -> Result<Option<Vec<u8>>, String> {
    release_record(app, plan, target, vec![])?
        .map(|record| serde_json::to_vec_pretty(&record))
        .transpose()
        .map_err(|e| e.to_string())
}

pub fn release_record(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    providers: LinkedCalls,
) -> Result<Option<Release>, String> {
    if recorded_providers(plan, target).next().is_none() {
        if target == Target::Ios {
            let manifest = read_manifest(app)?;
            check_ios_background(&manifest, &BTreeSet::new())?;
            ios_background_audio(&manifest, [], plays_media(plan))?;
        }
        return Ok(None);
    }
    inspect_selected(app, plan, target, providers).map(Some)
}

/// The empty candidate remains inspectable when an update removes its last use.
pub fn inspect(app: &Path, plan: &exact_plan::Plan, target: Target) -> Result<Release, String> {
    inspect_selected(app, plan, target, vec![])
}

/// Check an app's call provider before the Apple builder links the platform
/// packages. Only an app-owned provider can require `device.calls`.
pub fn check_ios_calls(app: &Path, plan: &exact_plan::Plan) -> Result<(), String> {
    let packages = provider_ids(plan)
        .filter(|id| app_owned(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    selected_release(app, Target::Ios, "calls", &packages, vec![]).map(drop)
}

fn inspect_selected(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    providers: LinkedCalls,
) -> Result<Release, String> {
    let packages = recorded_providers(plan, target)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let manifest = read_manifest(app)?;
    let id = manifest["app"]["id"]
        .as_str()
        .or_else(|| manifest["id"].as_str())
        .ok_or("local modules need an app.id for a release")?;
    if target == Target::Ios {
        ios_background_audio(&manifest, packages.iter().copied(), plays_media(plan))?;
    }
    selected_release(app, target, id, &packages, providers)
}

/// Keep the provider's schema, grants and reachable symbols bound to the same executable.
pub fn linux_providers(
    app: &Path,
    plan: &exact_plan::Plan,
    notifications: impl FnOnce() -> ModuleSchema,
    source: &[u8],
) -> Result<(Release, Option<ModuleSchema>), String> {
    let standard = provider_ids(plan)
        .find(|id| provider_interface(id) == NOTIFICATIONS)
        .map(|id| {
            let mut schema = linked_slice(
                plan,
                id,
                notifications(),
                &[("local", &[SCHEDULE])],
                include_bytes!("../../../registry/declarations/notifications.json"),
            )?;
            // Another target's rule can name a slice that this executable leaves out.
            let slices: BTreeSet<_> = schema.slices.iter().map(|s| &s.name).collect();
            for target in schema.providers.iter_mut().flat_map(|p| &mut p.targets) {
                for rule in &mut target.predicates {
                    if rule.field == crate::SLICE_PREDICATE {
                        rule.allowed_values.retain(|name| slices.contains(name));
                    }
                }
            }
            // The app checks the schema again when it starts. Refuse a bad one in the build.
            schema
                .validate()
                .map_err(|errors| format!("{id}: {}", errors[0]))?;
            Ok::<_, String>(schema)
        })
        .transpose()?;
    let mut providers = vec![];
    if let Some(schema) = &standard {
        let digest = crate::digest::sha256_hex(source);
        providers.push((
            schema.clone(),
            BTreeMap::from([(schema.package_id.clone(), digest)]),
        ));
    }
    let release = inspect_selected(app, plan, Target::Linux, providers)?;
    Ok((release, standard))
}
