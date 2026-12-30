use super::{Requests, ANDROID};
use crate::native_views::{car, catalog, wear};
use exact_module_schema::android::{Component, Metadata, BLUETOOTH_SCAN, READ_EXTERNAL_STORAGE};
use exact_module_schema::BundleContribution::{
    self, AndroidApplication, AndroidBluetoothScanNeverForLocation, AndroidComponent,
    AndroidFeature, AndroidMetadata, AndroidPermission, AndroidQueryAction, AndroidQueryPackage,
    AndroidQueryProvider, AndroidReadExternalStorageThrough32,
};
use roxmltree::{Attribute, Node};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const APP: &str = "android/AndroidManifest.xml";
pub(super) const STARTUP: &str = "androidx.startup.InitializationProvider";
pub(super) const TOOLS: &str = "http://schemas.android.com/tools";
const SPECIAL_USE: &str = "android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE";

// A declaration is identified by its archive digest and position, even across providers.
type Matches = BTreeSet<(String, usize)>;

#[derive(Default)]
pub(super) struct Approvals {
    allowed: BTreeMap<String, BundleContribution>,
    removals: BTreeMap<(String, Option<String>), Matches>,
    packages: BTreeSet<String>,
    removed_startup: bool,
    /// Elements that several libraries declare, with the metadata that they ask for.
    shared: BTreeMap<String, Component>,
    /// Elements that the app has not approved as its libraries declare them, with those libraries.
    unapproved: BTreeMap<String, (Component, BTreeSet<String>)>,
    pub(super) protocols: BTreeSet<String>,
    /// The hosts of `host.android.appLinks`.
    pub(super) hosts: BTreeSet<String>,
    pub(super) selected: BTreeSet<BundleContribution>,
    pub(super) pending_sdk: bool,
    /// The slug of the local module whose manifest is read.
    pub(super) module: String,
    /// The local module that records the location after the user leaves the app.
    pub(super) recorder: Option<String>,
}

/// Whether this attribute of a build tool changes nothing: the merge that is the default, or a note
/// that only lint reads.
fn idle(a: &Attribute) -> bool {
    a.namespace() == Some(TOOLS)
        && match a.name() {
            "node" => a.value() == "merge",
            "ignore" | "targetApi" => true,
            _ => false,
        }
}

/// How many attributes of this element the build has to understand.
fn attributes(node: Node) -> usize {
    node.attributes().filter(|a| !idle(a)).count()
}

fn location_service(c: &Component) -> bool {
    let types = c.attributes.get("foregroundServiceType");
    c.element == "service" && types.is_some_and(|types| types.split('|').any(|t| t == "location"))
}

fn needs_checked_base(c: &Component) -> bool {
    c.element == "service"
        && c.attributes.get("exported").is_some_and(|v| v == "true")
        && !c.attributes.contains_key("permission")
}

/// The type of a component whose class is in the Kotlin of a local module or a standard
/// package. Only a standard package can have a receiver of its own.
pub(super) fn module_type(c: &Component) -> Option<&'static str> {
    if needs_checked_base(c) {
        return if wear::is_listener(c) {
            Some(wear::BASE)
        } else if catalog::is_browser(c) {
            Some(catalog::BASE)
        } else if car::is_car(c) {
            Some(car::BASE)
        } else {
            None
        };
    }
    let standard = c.name.starts_with("exact.modules.");
    let module = standard || c.name.starts_with("exact.local.");
    match c.element.as_str() {
        "service" if module => Some("android.app.Service"),
        "provider" if module => Some("android.content.ContentProvider"),
        "receiver" if standard => Some("android.content.BroadcastReceiver"),
        _ => None,
    }
}

pub(super) fn playback_permission(item: &BundleContribution) -> bool {
    matches!(item, AndroidPermission { name } if crate::hybrid_verify::PLAYBACK_PERMISSIONS.contains(&name.as_str()))
}

impl Approvals {
    /// The app's libraries have already been read. A matching package marker handles the
    /// remaining permission request, including when several archives each drop their own.
    pub(super) fn cover_permissions(&mut self, package: &Self) {
        self.removals.retain(|(key, selector), matches| {
            !key.starts_with("uses-permission ")
                || matches.len() > 1
                || !package.removals.keys().any(|(name, scope)| {
                    scope.is_some() && name == key && (selector.is_none() || selector == scope)
                })
        });
    }

    /// Add what a standard package approves and return its keys. What the app's manifest keeps, sets
    /// or removes itself stays that way.
    pub(super) fn adopt(&mut self, package: Self) -> Vec<String> {
        self.cover_permissions(&package);
        let dropped: BTreeSet<_> = self.removals.keys().map(|(key, _)| key.clone()).collect();
        for (key, matches) in package.removals {
            let scoped_permission = key.1.is_some() && key.0.starts_with("uses-permission ");
            if scoped_permission
                || (!self.allowed.contains_key(&key.0) && !dropped.contains(&key.0))
            {
                self.removals.entry(key).or_insert(matches);
            }
        }
        let mut keys = Vec::new();
        for (key, item) in package.allowed {
            if dropped.contains(&key) {
                continue;
            }
            let item = match (item, self.allowed.remove(&key)) {
                // A library of the app's own modules can declare another part of the element.
                (AndroidComponent(mut whole), Some(AndroidComponent(app))) if in_parts(&app) => {
                    join(&mut whole, app);
                    AndroidComponent(whole)
                }
                (item, app) => app.unwrap_or(item),
            };
            self.allowed.insert(key.clone(), item);
            keys.push(key);
        }
        keys
    }

    /// Select what a package adds without a declaration in a library, such as its service.
    pub(super) fn complete(&mut self, keys: Vec<String>) {
        for key in keys {
            if !self.shared.contains_key(&key) {
                self.selected.insert(self.allowed[&key].clone());
            }
        }
    }

    pub(super) fn application(
        &mut self,
        source: &str,
        attribute: &str,
        value: &str,
    ) -> Result<(), String> {
        let key = format!("application/{attribute}");
        let item = AndroidApplication {
            attribute: attribute.into(),
            value: value.into(),
        };
        if source == APP {
            self.allowed.insert(key, item);
        } else if self.allowed.get(&key) == Some(&item) {
            self.selected.insert(item);
        } else {
            return Err(format!(
                "Approve {key} with android:{attribute}=\"{value}\" in {APP}."
            ));
        }
        Ok(())
    }

    pub(super) fn has_components(&self) -> bool {
        !self.shared.is_empty()
            || self.selected.iter().any(|item| match item {
                // `component_tree` gives an app with only private activities, or with the
                // library that the host declares for foldables, no digest.
                AndroidComponent(c) => match c.element.as_str() {
                    "activity" => c.attributes["exported"] == "true",
                    "uses-library" => c.name != crate::hybrid_verify::WINDOW_EXTENSIONS,
                    _ => true,
                },
                AndroidApplication { .. }
                | AndroidMetadata {
                    value: Metadata::File { .. },
                    ..
                } => true,
                _ => playback_permission(item),
            })
    }

    pub(super) fn check(&mut self, package: &str, errors: &mut Vec<String>) {
        if let Some(id) = self.recorder.take().filter(|_| !self.pending_sdk) {
            let unapproved = self.unapproved.values().map(|(element, _)| element);
            if !self.shared.values().chain(unapproved).any(location_service) {
                errors.push(format!(
                    "{id} requires geolocation.background-updates, and Android stops the location updates of an app in the background without a foreground service. Declare a <service> with android:foregroundServiceType=\"location\" in modules/{}/android/AndroidManifest.xml and approve it in {APP}.",
                    id.trim_start_matches("local/")
                ));
            }
        }
        let shared = std::mem::take(&mut self.shared);
        self.selected
            .extend(shared.into_values().map(AndroidComponent));
        for (key, (element, sources)) in std::mem::take(&mut self.unapproved) {
            let sources = Vec::from_iter(sources).join(", ");
            let xml = element.xml().replace("><", ">\n<");
            errors.push(format!(
                "Approve {key} from {sources} with this element in {APP}, or do without it:\n{xml}"
            ));
        }
        self.check_hosts(package, errors);
        let mut activities = BTreeSet::new();
        let mut aliases = Vec::new();
        let mut authorities = BTreeSet::new();
        for item in &self.selected {
            match item {
                AndroidComponent(c) => match c.element.as_str() {
                    "service" if needs_checked_base(c) => {
                        if module_type(c).is_none() {
                            errors.push(format!("Service {} is exported without a permission. Add android:permission or make it private.", c.name));
                        }
                    }
                    "activity" => {
                        activities.insert(&c.name);
                    }
                    "activity-alias" => aliases.push((&c.name, &c.attributes["targetActivity"])),
                    "provider" => {
                        let authority =
                            c.attributes["authorities"].replace("${applicationId}", package);
                        if !authorities.insert(authority.clone()) {
                            errors.push(format!("Duplicate provider authority {authority}. Use distinct authorities."));
                        }
                        if c.name == STARTUP && self.removed_startup {
                            errors.push(format!("Keep {STARTUP} from androidx.startup or remove every library declaration of this provider."));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        for (alias, target) in aliases {
            if activities.contains(alias) || (!self.pending_sdk && !activities.contains(target)) {
                errors.push(format!("Give activity-alias {alias} a distinct name and select its target activity {target}."));
            }
        }
        for ((key, selector), matches) in &self.removals {
            let count = matches.len();
            if count != 1 && !(count == 0 && self.pending_sdk) {
                let from = selector
                    .as_ref()
                    .map_or(String::new(), |s| format!(" from {s}"));
                let packages = self.packages.iter().cloned().collect::<Vec<_>>().join(", ");
                errors.push(format!("{APP}: removal of {key}{from} matched {count} declarations. Use tools:selector to name one declaring package or delete the marker. Selected packages [{packages}]."));
            }
        }
    }

    pub(super) fn element(
        &mut self,
        source: &str,
        archive: Option<&str>,
        parent: &str,
        mut node: Node,
        requests: &mut Requests,
    ) -> Result<(), String> {
        let app = source == APP;
        let package = node
            .document()
            .root_element()
            .attribute("package")
            .unwrap_or("");
        if archive.is_some() && !package.is_empty() {
            self.packages.insert(package.into());
        }
        if parent == "queries/" && !matches!(node.tag_name().name(), "package" | "provider") {
            if node.tag_name() != "intent".into() {
                return Err(
                    "Use an intent with one action, a package or a provider in queries.".into(),
                );
            }
            let action = node
                .first_element_child()
                .ok_or("Expected a query action.")?;
            if action.tag_name() != "action".into()
                || attributes(node) != 0
                || action.next_sibling_element().is_some()
            {
                return Err("Use one literal action per library query intent.".into());
            }
            node = action;
        }
        let tag = node.tag_name();
        let name = node.attribute((ANDROID, "name")).unwrap_or("");
        let own = parent.is_empty().then(|| own_permission(node)).flatten();
        let key = if own.is_some() {
            format!("permission {name}")
        } else {
            format!("{parent}{tag:?} {name}").trim_end().to_owned()
        };
        let kind = (parent, tag.name());
        let removable = matches!(
            kind,
            ("", "uses-permission" | "uses-feature")
                | (
                    "application/",
                    "activity"
                        | "meta-data"
                        | "provider"
                        | "receiver"
                        | "activity-alias"
                        | "service"
                        | "uses-library"
                )
                | ("queries/", "action" | "package" | "provider")
        );
        let unsupported = || {
            let remedy = if removable && archive.is_some() {
                format!("Drop it with tools:node=\"remove\" in the app's {APP}")
            } else {
                "Remove this element".into()
            };
            let open = tag.name() != "activity"
                && node.attribute((ANDROID, "exported")) == Some("true")
                && !node.has_attribute((ANDROID, "permission"));
            let child = refused_child(node).filter(|_| parent == "application/");
            let attribute = node.attributes().find(|a| {
                is_component(kind) && a.namespace() != Some(TOOLS) && attribute(node, a).is_none()
            });
            let directive = node.attributes().find(|a| {
                let removal = app && matches!(a.name(), "node" | "selector");
                a.namespace() == Some(TOOLS) && !idle(a) && !removal
            });
            let reason = if open {
                " It is exported without a permission.".into()
            } else if let Some(a) = directive {
                let value = a.value().escape_debug();
                format!(" Its tools:{}=\"{value}\" is not supported.", a.name())
            } else if let Some(a) = attribute {
                let prefix = a.namespace().map_or("", |_| "android:");
                let value = a.value().escape_debug();
                format!(" Its {prefix}{}=\"{value}\" is not supported.", a.name())
            } else if let Some(child) = child {
                format!(" {child}")
            } else {
                String::new()
            };
            format!("unsupported Android contribution {key}.{reason} {remedy} or use a library without it (LLP 1172.008.003 D2–D3).")
        };
        let named = if kind == ("queries/", "provider") && !node.has_attribute((ANDROID, "name")) {
            true
        } else if parent == "application/" {
            class_name(name)
        } else {
            own.is_some() || identifier(name)
        };
        if tag.namespace().is_some() || !named {
            return Err(unsupported());
        }
        if app && node.attribute((TOOLS, "node")) == Some("remove") {
            let selector = node.attribute((TOOLS, "selector"));
            if node.first_element_child().is_some()
                || node.attributes().len() != 2 + usize::from(selector.is_some())
                || selector == Some("")
                || !removable
            {
                return Err(unsupported());
            }
            if self
                .removals
                .insert((key.clone(), selector.map(str::to_owned)), Matches::new())
                .is_some()
            {
                return Err(format!("Duplicate removal for {key}. Keep one marker."));
            }
            return Ok(());
        }
        if app && own.is_some() && tag.name() == "uses-permission" {
            return Ok(());
        }
        let contribution = own.or_else(|| parse(node, kind));
        if app {
            let contribution = contribution.ok_or_else(unsupported)?;
            if matches!(
                contribution,
                AndroidPermission { .. }
                    | AndroidBluetoothScanNeverForLocation
                    | AndroidReadExternalStorageThrough32
            ) {
                requests.insert((name.into(), source.into()));
            }
            if matches!(
                contribution,
                AndroidBluetoothScanNeverForLocation | AndroidReadExternalStorageThrough32
            ) {
                self.selected.insert(contribution.clone());
            }
            if self.allowed.insert(key.clone(), contribution).is_some() {
                return Err(format!(
                    "Duplicate approval for {key}. Keep one declaration."
                ));
            }
            return Ok(());
        }
        let mut remove = false;
        if let Some(digest) = archive {
            for ((label, selector), matches) in &mut self.removals {
                if label != &key || selector.as_deref().is_some_and(|s| s != package) {
                    continue;
                }
                let optional =
                    matches!(&contribution, Some(AndroidFeature { required, .. }) if !required);
                if remove || tag.name() == "uses-feature" && !optional {
                    return Err(format!("Cannot remove {key}. Keep required features and use at most one matching marker."));
                }
                matches.insert((digest.into(), node.range().start));
                self.removed_startup |=
                    name == STARTUP && package == "androidx.startup" && tag.name() == "provider";
                remove = true;
            }
        }
        if !remove {
            let contribution = contribution.ok_or_else(unsupported)?;
            if let AndroidComponent(c) = &contribution {
                if c.element == "service"
                    && node.descendants().any(|child| {
                        child.has_tag_name("action")
                            && child.attribute((ANDROID, "name")) == Some(catalog::ACTION)
                    })
                {
                    return Err(format!("Remove {} from the filters of {}. Declare the browser with host.android.mediaBrowserService.", catalog::ACTION, c.name));
                }
                if c.element == "provider" && c.name == STARTUP {
                    for (entry, value) in &c.metadata {
                        let Metadata::Value(value) = value else {
                            continue;
                        };
                        if value.starts_with('@') {
                            return Err(format!("{STARTUP} metadata {entry} uses {value}. In the library and its approval, write the literal value."));
                        }
                    }
                }
                if matches!(c.element.as_str(), "activity" | "activity-alias") {
                    self.check_routes(node, name)?;
                }
            }
            // A storage limit narrows access even when a second declaration is bare.
            if contribution == AndroidReadExternalStorageThrough32 {
                requests.insert((name.into(), source.into()));
                self.selected.insert(contribution);
                return Ok(());
            }
            // The module needs the permission by name. Only the app can make the assertion.
            if contribution == AndroidBluetoothScanNeverForLocation {
                requests.insert((name.into(), source.into()));
            }
            if let AndroidPermission { name } = contribution {
                requests.insert((name, source.into()));
            } else if !self.select(&key, contribution.clone()) {
                if let AndroidComponent(c) = contribution {
                    let whole = match self.allowed.get(&key) {
                        Some(AndroidComponent(approved)) if in_parts(&c) => approved.clone(),
                        _ => c.clone(),
                    };
                    let (whole, sources) = self
                        .unapproved
                        .entry(key)
                        .or_insert_with(|| (whole, BTreeSet::new()));
                    join(whole, c);
                    sources.insert(source.escape_debug().to_string());
                    return Ok(());
                }
                return Err(format!("Approve {key} with matching attributes in the app's {APP}. Use a library without it if it is unwanted."));
            }
        }
        Ok(())
    }

    fn check_routes(&self, node: Node, name: &str) -> Result<(), String> {
        for filter in node.children().filter(|n| n.has_tag_name("intent-filter")) {
            if !filter.children().any(|n| {
                n.has_tag_name("action")
                    && n.attribute((ANDROID, "name")) == Some("android.intent.action.VIEW")
            }) {
                continue;
            }
            for scheme in filter
                .children()
                .filter_map(|n| n.attribute((ANDROID, "scheme")))
            {
                if self.protocols.contains(&scheme.to_ascii_lowercase()) {
                    return Err(format!("{name} and app.json protocol_handlers both handle {scheme}. Choose a distinct app scheme or remove the library activity."));
                }
            }
        }
        Ok(())
    }

    /// A library's filter names no path, so it takes every address of its hosts.
    fn check_hosts(&self, package: &str, errors: &mut Vec<String>) {
        if self.hosts.is_empty() {
            return;
        }
        for item in &self.selected {
            let AndroidComponent(c) = item else { continue };
            if !matches!(c.element.as_str(), "activity" | "activity-alias") {
                continue;
            }
            for filter in &c.filters {
                // Android combines each scheme with every host and compares hosts without case.
                if !filter.contains(r#"<action android:name="android.intent.action.VIEW""#)
                    || !filter.contains(r#" android:scheme="https""#)
                {
                    continue;
                }
                let filter = filter
                    .replace("${applicationId}", package)
                    .to_ascii_lowercase();
                for host in self
                    .hosts
                    .iter()
                    .filter(|host| filter.contains(&format!(r#" android:host="{host}""#)))
                {
                    errors.push(format!("{} and app.json host.android.appLinks both handle https://{host}. Remove the host from appLinks or remove the library activity.", c.name));
                }
            }
        }
    }

    fn select(&mut self, key: &str, item: BundleContribution) -> bool {
        let Some(allowed) = self.allowed.get(key) else {
            return false;
        };
        match (item, allowed) {
            (AndroidComponent(c), AndroidComponent(approved)) if in_parts(&c) => {
                // Each library requests a part of the approved element, such as its initializers.
                let mut expected = approved.clone();
                expected
                    .metadata
                    .retain(|key, _| c.metadata.contains_key(key));
                if c.element == "service" {
                    expected
                        .properties
                        .retain(|key, _| c.properties.contains_key(key));
                    expected
                        .attributes
                        .retain(|key, _| c.attributes.contains_key(key));
                    expected.filters.retain(|f| c.filters.contains(f));
                }
                if c != expected {
                    return false;
                }
                let mut c = c;
                if c.element == "service" {
                    // The app can say more about how its service runs than a library does.
                    c.attributes.clone_from(&approved.attributes);
                    c.properties.clone_from(&approved.properties);
                }
                self.shared
                    .entry(key.into())
                    .and_modify(|whole| join(whole, c.clone()))
                    .or_insert(c);
            }
            (item, allowed) if &item == allowed => {
                self.selected.insert(item);
            }
            _ => return false,
        }
        true
    }
}

/// Whether several libraries may each declare a part of this element.
fn in_parts(c: &Component) -> bool {
    c.name == STARTUP && c.element == "provider" || c.element == "service"
}

/// Add what one library declares of an element to what the others do.
fn join(whole: &mut Component, part: Component) {
    whole.attributes.extend(part.attributes);
    whole.metadata.extend(part.metadata);
    whole.properties.extend(part.properties);
    for filter in part.filters {
        if !whole.filters.contains(&filter) {
            whole.filters.push(filter);
        }
    }
}

/// A permission under the app's own package that its signature protects, so no other app can
/// hold it. AndroidX declares and requests one. A single approval covers both elements.
fn own_permission(node: Node) -> Option<BundleContribution> {
    let name = node.attribute((ANDROID, "name"))?;
    let level = node.attribute((ANDROID, "protectionLevel"));
    let valid = match node.tag_name().name() {
        "permission" => level == Some("signature") && attributes(node) == 2,
        "uses-permission" => attributes(node) == 1,
        _ => false,
    };
    let own = name
        .strip_prefix("${applicationId}.")
        .is_some_and(identifier);
    (valid && own && node.first_element_child().is_none()).then(|| {
        AndroidComponent(Component {
            element: "permission".into(),
            name: name.into(),
            attributes: [("protectionLevel".into(), "signature".into())].into(),
            metadata: BTreeMap::new(),
            properties: BTreeMap::new(),
            filters: Vec::new(),
        })
    })
}

fn identifier(name: &str) -> bool {
    !matches!(name, "EXACT_PACKAGE" | "EXACT_APP_NAME")
        && name.len() >= 2
        && name.split('.').all(identifier_part)
}

fn identifier_part(part: &str) -> bool {
    part.as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_component((parent, tag): (&str, &str)) -> bool {
    let tags = [
        "activity",
        "provider",
        "activity-alias",
        "receiver",
        "service",
    ];
    parent == "application/" && tags.contains(&tag)
}

/// The elements whose `<meta-data>` can name an XML file.
const NAMES_FILES: [&str; 2] = ["application", "service"];

fn parse(node: Node, kind: (&str, &str)) -> Option<BundleContribution> {
    let nested = node.first_element_child().is_some();
    if is_component(kind) {
        return component(node, kind.1);
    }
    if nested {
        return None;
    }
    let mut attrs = BTreeMap::new();
    for attr in node.attributes().filter(|a| !idle(a)) {
        if attr.namespace() != Some(ANDROID)
            || matches!(attr.value(), "EXACT_PACKAGE" | "EXACT_APP_NAME")
            || !attr
                .value()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._@:/-|$".contains(&c))
        {
            return None;
        }
        attrs.insert(attr.name(), attr.value().to_owned());
    }
    let name = if kind == ("queries/", "provider") {
        attrs.remove("name").unwrap_or_default()
    } else {
        attrs.remove("name")?
    };
    let contribution = match kind {
        ("", "uses-permission") => match (
            name.as_str(),
            attrs.remove("usesPermissionFlags").as_deref(),
            attrs.remove("maxSdkVersion").as_deref(),
        ) {
            (_, None, None) => AndroidPermission { name },
            (BLUETOOTH_SCAN, Some("neverForLocation"), None) => {
                AndroidBluetoothScanNeverForLocation
            }
            (READ_EXTERNAL_STORAGE, None, Some("32")) => AndroidReadExternalStorageThrough32,
            _ => return None,
        },
        ("", "uses-feature") => AndroidFeature {
            name,
            required: attrs
                .remove("required")
                .map_or(Some(true), |v| v.parse().ok())?,
        },
        ("queries/", "action") => AndroidQueryAction { name },
        ("queries/", "package") => AndroidQueryPackage { name },
        ("queries/", "provider") => AndroidQueryProvider {
            name,
            authorities: attrs.remove("authorities").filter(|v| address(v))?,
        },
        ("application/", "uses-library") => {
            let required = attrs.remove("required").unwrap_or("true".into());
            if !matches!(required.as_str(), "true" | "false") {
                return None;
            }
            AndroidComponent(Component {
                element: kind.1.into(),
                name,
                attributes: [("required".into(), required)].into(),
                metadata: BTreeMap::new(),
                properties: BTreeMap::new(),
                filters: Vec::new(),
            })
        }
        ("application/", "meta-data") => {
            let owner = node.parent_element()?.tag_name().name();
            let value = match (attrs.remove("value"), attrs.remove("resource")) {
                (Some(value), None) => Metadata::Value(value),
                (None, Some(resource))
                    if NAMES_FILES.contains(&owner)
                        && resource.strip_prefix("@xml/").is_some_and(identifier_part) =>
                {
                    Metadata::File { resource }
                }
                _ => return None,
            };
            AndroidMetadata { name, value }
        }
        _ => return None,
    };
    attrs.is_empty().then_some(contribution)
}

fn address(value: &str) -> bool {
    if value == "${applicationId}" {
        return true;
    }
    if matches!(value, "EXACT_PACKAGE" | "EXACT_APP_NAME") {
        return false;
    }
    let host = value.strip_prefix("${applicationId}.").unwrap_or(value);
    host.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// A class, which can be nested in another one.
fn class_name(name: &str) -> bool {
    name.split('$').all(identifier)
}

pub(super) fn component_name(name: &str) -> bool {
    class_name(name)
        && name.contains('.')
        && !matches!(
            name,
            crate::hybrid_verify::HYBRID_ACTIVITY | crate::native_views::protocol::DOCUMENT
        )
}

/// Whether an attribute of a component says more than its default, or `None` if it is not admitted.
fn attribute(node: Node, a: &Attribute) -> Option<bool> {
    let tag = node.tag_name().name();
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic());
    let words = |value: &str| value.split('|').all(word);
    let resource = |kinds: &[&str]| {
        let name = kinds.iter().find_map(|kind| a.value().strip_prefix(kind));
        name.is_some_and(identifier)
    };
    let value = a.value();
    let boolean = matches!(value, "true" | "false");
    let valid = match (a.namespace()?, a.name()) {
        (ANDROID, "name") => return Some(false),
        // The default of every component.
        (ANDROID, "enabled") if value == "true" => return Some(false),
        // The process of the app, which is the default too.
        (ANDROID, "process") if value.is_empty() => return Some(false),
        // Android reads it from a view or a theme, not from an activity's declaration.
        (ANDROID, "fitsSystemWindows") if tag == "activity" && boolean => return Some(false),
        (ANDROID, "exported" | "enabled") if boolean => true,
        // A library can enable a component from an API level on, with a boolean of its own.
        (ANDROID, "enabled") => resource(&["@bool/"]),
        (ANDROID, "permission") => identifier(value) && value.contains('.'),
        (ANDROID, "directBootAware") if matches!(tag, "provider" | "receiver" | "service") => {
            boolean
        }
        (ANDROID, "visibleToInstantApps") if matches!(tag, "activity" | "provider" | "service") => {
            boolean
        }
        (ANDROID, "excludeFromRecents" | "stateNotNeeded") if tag == "activity" => boolean,
        (ANDROID, "multiprocess") if tag == "provider" => boolean,
        (ANDROID, "stopWithTask") if tag == "service" => boolean,
        // The system shows both for a service that a person picks, such as a Quick Settings tile.
        (ANDROID, "label") if tag == "service" => literal(value) || resource(&["@string/"]),
        (ANDROID, "icon") if tag == "service" => {
            resource(&["@drawable/", "@mipmap/", "@android:drawable/"])
        }
        // aapt2 refuses a word that Android does not have.
        (ANDROID, "foregroundServiceType") if tag == "service" => words(value),
        (ANDROID, "configChanges") if tag == "activity" => words(value),
        (ANDROID, "launchMode") if tag == "activity" => word(value),
        (ANDROID, "initOrder") if tag == "provider" => value.parse::<i32>().is_ok(),
        (ANDROID, "grantUriPermissions") if tag == "provider" => {
            value == "false"
                || value == "true" && node.attribute((ANDROID, "exported")) == Some("false")
        }
        (ANDROID, "authorities") if tag == "provider" => address(value),
        (ANDROID, "targetActivity") if tag == "activity-alias" => class_name(value),
        (ANDROID, "theme") if tag == "activity" => resource(&["@style/", "@android:style/"]),
        _ => false,
    };
    valid.then_some(true)
}

fn component(node: Node, tag: &str) -> Option<BundleContribution> {
    let name = node.attribute((ANDROID, "name"))?;
    if !component_name(name) {
        return None;
    }
    let mut attributes = BTreeMap::new();
    for a in node.attributes().filter(|a| !idle(a)) {
        if attribute(node, &a)? {
            attributes.insert(a.name().to_owned(), a.value().to_owned());
        }
    }
    let exported = attributes.get("exported")? == "true";
    let guarded = attributes.contains_key("permission")
        || tag == "provider" && node.attribute((ANDROID, "enabled")) == Some("false");
    if exported && tag != "activity" && !guarded {
        return None;
    }
    if tag == "provider" {
        attributes.get("authorities")?;
    }
    if tag == "activity-alias" {
        attributes.get("targetActivity")?;
    }
    let mut component = Component {
        element: tag.into(),
        name: name.into(),
        attributes,
        metadata: BTreeMap::new(),
        properties: BTreeMap::new(),
        filters: Vec::new(),
    };
    for child in node.children().filter(Node::is_element) {
        add_child(&mut component, child)?;
    }
    // Only another app needs a filter, and an activity that others can open needs one.
    if tag == "activity"
        && (exported == component.filters.is_empty() || !exported && !component.metadata.is_empty())
    {
        return None;
    }
    // Two manifests can list the same filters in a different order.
    component.filters.sort();
    Some(AndroidComponent(component))
}

/// Add a child element to its component, or return `None` if it is not admitted there.
fn add_child(component: &mut Component, child: Node) -> Option<()> {
    if child.tag_name() == "intent-filter".into() {
        component.filters.push(filter(child)?);
        return Some(());
    }
    let replaced = if child.tag_name() == "meta-data".into() {
        let AndroidMetadata { name, value } = parse(child, ("application/", "meta-data"))? else {
            return None;
        };
        // Component registries put their own word before the class: `backend:sdk.Factory`.
        if !name.split(':').all(class_name) {
            return None;
        }
        component.metadata.insert(name, value).is_some()
    } else if child.tag_name() == "property".into() {
        let types = component.attributes.get("foregroundServiceType")?;
        let name = child.attribute((ANDROID, "name"))?;
        let value = child.attribute((ANDROID, "value"))?;
        if name != SPECIAL_USE
            || !types.split('|').any(|word| word == "specialUse")
            || attributes(child) != 2
            || child.first_element_child().is_some()
            || !literal(value)
        {
            return None;
        }
        let (name, value) = (name.into(), value.into());
        component.properties.insert(name, value).is_some()
    } else {
        return None;
    };
    (!replaced).then_some(())
}

/// Say which child keeps a component from being admitted, if one does.
fn refused_child(node: Node) -> Option<String> {
    let mut component = Component {
        element: String::new(),
        name: String::new(),
        attributes: node
            .attributes()
            .filter(|a| a.namespace() == Some(ANDROID))
            .map(|a| (a.name().into(), a.value().into()))
            .collect(),
        metadata: BTreeMap::new(),
        properties: BTreeMap::new(),
        filters: Vec::new(),
    };
    let child = node
        .children()
        .filter(Node::is_element)
        .find(|child| add_child(&mut component, *child).is_none())?;
    let tag = child.tag_name().name();
    let name = child.attribute((ANDROID, "name")).unwrap_or("");
    Some(if tag == "property" && name == SPECIAL_USE {
        format!("Its property {name} needs one literal value and the service type specialUse.")
    } else {
        let label = format!("{tag} {name}");
        let label = label.trim_end().escape_debug();
        format!("Its child {label} is not supported.")
    })
}

/// Whether the packaged manifest holds this text as it is written. `aapt2` reads a leading `@`
/// or `?` as a reference and a backslash as an escape, and the build fills in placeholders.
fn literal(value: &str) -> bool {
    !value.trim().is_empty()
        && !value.trim_start().starts_with(['@', '?'])
        && !value.contains(|c: char| c == '\\' || c.is_control())
        && !["${", "EXACT_PACKAGE", "EXACT_APP_NAME"]
            .iter()
            .any(|placeholder| value.contains(placeholder))
}

fn filter(node: Node) -> Option<String> {
    let priority = node.attribute((ANDROID, "priority"));
    if attributes(node) != usize::from(priority.is_some()) {
        return None;
    }
    let mut xml = match priority {
        Some(value) => format!(
            r#"<intent-filter android:priority="{}">"#,
            value.parse::<i32>().ok()?
        ),
        None => "<intent-filter>".into(),
    };
    let mut action = false;
    for child in node.children().filter(Node::is_element) {
        if child.first_element_child().is_some() || child.tag_name().namespace().is_some() {
            return None;
        }
        let tag = child.tag_name().name();
        match tag {
            "action" | "category" if attributes(child) == 1 => {
                let name = child.attribute((ANDROID, "name"))?;
                if !identifier(name)
                    || matches!(
                        name,
                        "android.intent.action.MAIN" | "android.intent.category.LAUNCHER"
                    )
                {
                    return None;
                }
                action |= tag == "action";
                xml.push_str(&format!(r#"<{tag} android:name="{name}"/>"#));
            }
            "data" if attributes(child) == 2 => {
                let scheme = child.attribute((ANDROID, "scheme"))?;
                let host = child.attribute((ANDROID, "host"))?;
                if !exact_module_schema::local::valid_scheme(scheme) || !address(host) {
                    return None;
                }
                xml.push_str(&format!(
                    r#"<data android:scheme="{scheme}" android:host="{host}"/>"#
                ));
            }
            _ => return None,
        }
    }
    xml.push_str("</intent-filter>");
    action.then_some(xml)
}
