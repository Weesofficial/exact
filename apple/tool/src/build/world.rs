#[path = "world_audit.rs"]
pub(super) mod world_audit;
use super::*;
use exact_diag::{ids, Diagnostic, Range};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::process::Command;
use surface::{crate_name, dependency, package_name, patches};
use world_audit::WorldRendererPolicy;

pub(super) fn header() -> &'static str {
    include_str!("../../../world/include/exact_world.h")
}

/// The value at a JSON pointer in the manifest that the build reads.
pub(crate) fn manifest_range(app_dir: &Path, pointer: &str) -> Option<Range> {
    use serde_json::value::RawValue;
    let file = if app_dir.join(".shells/app.json").is_file()
        && !contract::Manifest::generated_stale(app_dir)
    {
        ".shells/app.json"
    } else {
        "app.json"
    };
    let text = std::fs::read_to_string(app_dir.join(file)).ok()?;
    let mut value = text.as_str();
    for key in pointer.split('/').skip(1) {
        value = if value.starts_with('[') {
            let items: Vec<&RawValue> = serde_json::from_str(value).ok()?;
            items.get(key.parse::<usize>().ok()?)?.get()
        } else {
            let members: BTreeMap<String, &RawValue> = serde_json::from_str(value).ok()?;
            members.get(key)?.get()
        };
    }
    let span = text.substr_range(value)?;
    Some(Range::in_text(file, &text, span.start, span.end))
}

/// Resolve the world packages and the surfaces that receive logical contacts on iOS.
pub fn check_worlds(
    app_dir: &Path,
    manifest: &serde_json::Value,
) -> std::result::Result<(BTreeMap<String, String>, Vec<String>), Diagnostic> {
    let (worlds, contacts) = checked_contacts(app_dir, manifest)?;
    Ok((worlds, contacts.into_keys().collect()))
}

type WorldContacts = (BTreeMap<String, String>, BTreeMap<String, u8>);

pub(super) fn checked_contacts(
    app_dir: &Path,
    manifest: &serde_json::Value,
) -> std::result::Result<WorldContacts, Diagnostic> {
    let worlds = worlds(manifest)
        .map_err(|why| Diagnostic::new(ids::CHECK_FINDING, why.to_string()).actual("worlds"))?;
    let contacts = contact_surfaces(app_dir, manifest, &worlds)?;
    Ok((worlds, contacts))
}

fn contact_surfaces(
    app_dir: &Path,
    manifest: &serde_json::Value,
    worlds: &BTreeMap<String, String>,
) -> std::result::Result<BTreeMap<String, u8>, Diagnostic> {
    let mut surfaces = BTreeMap::new();
    for (path, limit) in [("/apple/twoFingerWorlds", 2), ("/multiTouchWorlds", 16)] {
        let Some(value) = manifest.pointer(path) else {
            continue;
        };
        let key = path[1..].replace('/', ".");
        let finding = |index: usize, message: String| {
            let mut finding = Diagnostic::new(ids::CHECK_FINDING, message).actual(&key);
            finding.range = manifest_range(app_dir, &format!("{path}/{index}"));
            finding
        };
        let names = value
            .as_array()
            .ok_or_else(|| finding(0, format!("{key} requires an array of world surface names")))?;
        for (index, name) in names.iter().enumerate() {
            let Some(surface) = name.as_str().filter(|name| {
                worlds
                    .get(*name)
                    .is_some_and(|row| surface::drawer(row).is_none())
            }) else {
                return Err(finding(
                    index,
                    format!("Declare {name} in worlds or remove it from {key}."),
                ));
            };
            if surfaces.insert(surface.to_owned(), limit).is_some() {
                return Err(finding(
                    index,
                    format!(
                        "List {name} only once across apple.twoFingerWorlds and multiTouchWorlds."
                    ),
                ));
            }
        }
    }
    Ok(surfaces)
}

fn contact_header() -> &'static str {
    include_str!("../../../world/include/exact_world_contacts.h")
}

// Games choose bindings at run time, including when restoring a save.
// A drawer, including a generated shader canvas, has no bindings.
fn has_game(worlds: &BTreeMap<String, String>) -> bool {
    worlds.values().any(|row| surface::drawer(row).is_none())
}

pub(super) fn motion_stub(worlds: &BTreeMap<String, String>) -> &'static str {
    if worlds.is_empty() || has_game(worlds) {
        ""
    } else {
        "struct WorldMotion { func listen(_ generation: UInt32, shaken: @escaping (Double) -> Void) {} }\n"
    }
}

pub(super) fn attach(
    root: &Path,
    worlds: &BTreeMap<String, String>,
    captured: bool,
    two_contacts: bool,
    bridge: &mut String,
    sources: &mut Vec<PathBuf>,
) {
    return_if!(worlds.is_empty());
    *bridge += header();
    if !captured {
        *bridge += "bool exact_session_set_surface_record(void *, const uint8_t *, size_t, const uint8_t *, size_t);\n     bool exact_session_take_surface_message(void *, const uint8_t **, size_t *, const uint8_t **, size_t *);\n";
    }
    if two_contacts {
        *bridge += contact_header();
        sources.push(root.join("apple/world/swift/TwoContactWorldView.swift"));
    }
    if surface::has_drawer(worlds) {
        *bridge += surface::header();
        if !captured {
            *bridge += &surface::surface_args_header("exact_session_");
        }
        for name in ["SurfaceView", "TouchInput", "TouchReader"] {
            sources.push(root.join(format!("apple/surface/swift/{name}.swift")));
        }
    }
    if has_game(worlds) {
        sources.push(root.join("apple/world/swift/WorldShake.swift"));
    }
    for name in ["WorldView", "WorldAudio", "WorldGamepads"] {
        sources.push(root.join(format!("apple/world/swift/{name}.swift")));
    }
}

/// Build and audit the object before deciding whether the executable still fits.
pub(super) fn prepare(
    app: &Path,
    worlds: (&BTreeMap<String, String>, &surface::Given),
    out: &Path,
    target: Option<&str>,
    keep: bool,
) -> Result<Option<PathBuf>> {
    let Some(target) = target.filter(|_| !worlds.0.is_empty()) else {
        return Ok(None);
    };
    let options = ArchiveOptions {
        keep,
        ..Default::default()
    };
    build_archive_with_options(&root(), app, worlds, target, out, options).map(Some)
}

pub(super) fn link(archive: &Path, worlds: &BTreeMap<String, String>, args: &mut Vec<String>) {
    args.push(archive.display().to_string());
    if has_game(worlds) {
        args.extend(swift_args("-framework", ["CoreMotion"]));
    }
    args.extend(swift_args(
        "-framework",
        [
            "Metal",
            "MetalPerformanceShaders",
            "GameController",
            "AVFoundation",
            "CoreText",
            "CoreGraphics",
            "CoreFoundation",
        ],
    ));
}

/// Each canvas declaration's site, and the surface it names.
fn canvases(plan: &exact_plan::Plan) -> impl Iterator<Item = (usize, Option<&str>)> {
    let canvas = exact_schema::NodeType::Canvas as u8;
    let nodes = plan.nodes.iter().enumerate();
    let nodes = nodes.filter(move |(_, node)| node.node_type == canvas);
    nodes.map(|(site, node)| (site, node.surface.map(|id| plan.str(plan.surface(id).name))))
}

/// The digest of what [`world_surface_selector`] holds by number, or nothing without a canvas.
pub(super) fn canvas_digest(plan: &exact_plan::Plan) -> Option<String> {
    let rows: Vec<_> = canvases(plan).collect();
    (!rows.is_empty()).then(|| delivery::digest(format!("{rows:?}")))
}

/// The world of a `canvas` that names none, on iOS and macOS: the first name in alphabetical
/// order. A shader's row belongs to the canvas that names the shader.
pub fn default_world(rows: &BTreeMap<String, String>) -> Option<&str> {
    let mut names = rows.keys().map(String::as_str);
    names.find(|name| !name.starts_with(exact_shader_build::SHADER))
}

/// An app with worlds lists this name, which begins with `prefix`. An update cannot change which
/// world a canvas shows.
pub fn world_table_name(prefix: &str, plan: &exact_plan::Plan, default: &str) -> Option<String> {
    canvas_digest(plan).map(|digest| format!("{prefix}{default}#{digest}"))
}

/// Scene nodes can be repeated or renumbered. Each keeps its canvas declaration's site.
pub fn world_surface_selector(plan: &exact_plan::Plan, default: &str) -> String {
    let mut out = String::from(
        "func worldSurface(_ row: ExactSceneSite?) -> String? {\n  switch row?.site {\n",
    );
    for (site, name) in canvases(plan) {
        let name = name.unwrap_or(default);
        let _ = writeln!(out, "  case {site}: return {name:?}");
    }
    out.push_str("  default: return nil\n  }\n}\n");
    out
}

pub(super) fn emit_view_hooks(out: &mut String, selection: &super::swift_hooks::SwiftHooks) {
    let world_type = if selection.contact_surfaces.is_empty() {
        "WorldView"
    } else {
        "TwoContactWorldView"
    };
    if selection.surfaces {
        out.push_str(&surface::swift_hooks(
            world_type,
            selection.shaders,
            selection.surface_events,
            selection.surface_colours,
            selection.colour_scopes,
            "acknowledgement == nil && !publication.unapplied && !applyingRevision",
            r#"
    guard let target = snapshot?.nativeTarget(id) else { return }
    nativeInput(target, kind, value: value)
  "#,
        ));
    }
    let world_type = format!("{world_type}.self");
    // A game beside the surfaces keeps the view that its world hears.
    let surface = if selection.surface_editor {
        "WritingSurface"
    } else {
        "SurfaceView"
    };
    let drawn = format!(
        "drawsSurface(worldSurface(snapshot?.row(id, .site))) ? {surface}.self : {world_type}"
    );
    let canvas_type = if selection.surfaces {
        &drawn
    } else if selection.worlds {
        &world_type
    } else if selection.canvas {
        "SceneCanvas.self"
    } else {
        "nil"
    };
    let _ = writeln!(
        out,
        "  @inline(__always) func canvasViewType(_ id: UInt32) -> UIView.Type? {{ {canvas_type} }}"
    );
    emit_swift_hooks(
        out,
        selection.worlds,
        &selection.world_selector,
        &selection.contact_surfaces,
        selection.surfaces,
    );
}

/// Generated `Links.swift` methods connecting `WorldView` to `SessionView` (P9: zero cost when unused).
pub(super) fn emit_swift_hooks(
    out: &mut String,
    worlds: bool,
    selector: &str,
    contacts: &[(String, u8)],
    surfaces: bool,
) {
    if !worlds {
        out.push_str("  @inline(__always) func worldFace(_ id: UInt32) {}\n");
        out.push_str("  @inline(__always) func drainWorldCommands() {}\n");
        return;
    }
    out.push_str(selector);
    out.push_str(
        r#"  func worldFace(_ id: UInt32) {
    guard let world = views[id] as? WorldView else { return }
    if world.onRecord == nil {
      guard let surface = worldSurface(snapshot?.row(id, .site)) else {
        NSLog("Exact world refusal: missing canvas surface for node %u", id)
        return
      }
      world.surfaceName = surface
"#,
    );
    if !contacts.is_empty() {
        out.push_str("      (world as? TwoContactWorldView)?.contactLimit = [");
        for (i, (name, limit)) in contacts.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(
                out,
                "String(decoding: {:?}, as: UTF8.self): {limit}",
                name.as_bytes()
            );
        }
        out.push_str("][surface] ?? 0\n");
    }
    if surfaces {
        // WorldView starts opaque. A surface can clear to transparent even in
        // a build that omits the appearance code.
        out.push_str(
            r#"      if let view = world as? SurfaceView {
        view.isOpaque = false
        view.attach(to: self, id)
      }
"#,
        );
    }
    out.push_str(
        r#"
      world.onRecord = { [weak self] json in
        guard let self, let s = self.session else { return }
        let nb = Array(surface.utf8), jb = Array(json.utf8)
        let ok = nb.withUnsafeBufferPointer { np in
          jb.withUnsafeBufferPointer { jp in
            exact_session_set_surface_record(s, np.baseAddress, np.count, jp.baseAddress, jp.count)
          }
        }
        if ok { self.take() }
      }
      world.onRefusal = { reason in NSLog("Exact world refusal: %@", reason) }
    }
    if world.window != nil { world.mountIfNeeded() }
  }
  func drainWorldCommands() {
    guard let s = session else { return }
"#,
    );
    if surfaces {
        out.push_str("    for view in views.values { (view as? SurfaceView)?.turned() }\n");
    }
    out.push_str(
        r#"    while true {
      var tPtr: UnsafePointer<UInt8>?
      var mPtr: UnsafePointer<UInt8>?
      var tLen = 0, mLen = 0
      if !exact_session_take_surface_message(s, &tPtr, &tLen, &mPtr, &mLen) { break }
      guard let tPtr, let mPtr else { continue }
      let target = String(decoding: UnsafeBufferPointer(start: tPtr, count: tLen), as: UTF8.self)
      let text = String(decoding: UnsafeBufferPointer(start: mPtr, count: mLen), as: UTF8.self)
      for view in views.values {
        if let world = view as? WorldView, world.surfaceName == target {
          _ = world.postMessage(text)
        }
      }
    }
  }
"#,
    );
}

/// The function each package a `worlds` row names exports: an
/// `exact_apple_world::WorldMake`, which builds the world for its surface.
pub(super) const ENTRY: &str = "apple_world";

const TABLE_PACKAGE: &str = "exact-apple-world-table";

/// The world table's source: one row a `worlds` entry, its surface and the
/// named package's [`ENTRY`], which `exact_apple_world::world_table!` makes
/// into the archive's `exact_world_mount`.
fn table_source(worlds: &BTreeMap<String, String>) -> Result<String> {
    table_source_with_shaders(worlds, &BTreeMap::new(), &BTreeMap::new())
}

fn table_source_with_shaders(
    worlds: &BTreeMap<String, String>,
    shaders: &BTreeMap<String, String>,
    assets: &BTreeMap<String, String>,
) -> Result<String> {
    let mut out = String::with_capacity(128 + worlds.len() * 96);
    out.push_str("//! The app's world table, written by the Apple build from its `worlds`.\nexact_apple_world::world_table! {\n");
    let is_world = |(_, row): &(&String, &String)| surface::drawer(row).is_none();
    for (surface, package) in worlds.iter().filter(is_world) {
        let krate = crate_name(package).ok_or_else(|| {
            format!("worlds.{surface} names {package}, which is no Rust package name; fix: name the world's Cargo package")
        })?;
        write!(out, "    {surface:?} => {krate}::{ENTRY}").unwrap();
        if let Some(shader) = shaders.get(surface) {
            write!(out, " => include_bytes!({shader:?})").unwrap();
            if let Some(asset) = assets.get(surface) {
                write!(out, " => include_bytes!({asset:?})").unwrap();
            }
        }
        out.push_str(",\n");
    }
    let mut separator = "    ;\n";
    for (index, (name, row)) in worlds.iter().enumerate() {
        if let Some((_, path)) = surface::drawer(row) {
            let file = surface::shader_file(index);
            out.push_str(std::mem::take(&mut separator));
            writeln!(
                out,
                "    {name:?} => {path} => include_bytes!({file:?}) => include!({:?}),",
                surface::FONTS
            )
            .unwrap();
        }
    }
    out.push_str("}\n");
    Ok(out)
}

/// Phase 1 (LLP 1225.002 D1/D2, LLP 1226.001 D3): bakes and verifies optional
/// multi-family asset bundles (`assets = true`) and Metal shader bundles for
/// every declared world whose policy is `WorldRendererPolicy::Baked`.
fn bake_and_verify_world_shaders(
    root: &Path,
    worlds: &BTreeMap<String, String>,
    world_dirs: &BTreeMap<String, PathBuf>,
    target: &str,
    crate_dir: &Path,
) -> Result<(
    BTreeMap<String, String>,
    BTreeMap<String, String>,
    Vec<Vec<u8>>,
)> {
    let bake_target = world_audit::bake_target_name(target)?;
    let mut baked = BTreeMap::new();
    let mut baked_assets = BTreeMap::new();
    let mut bundles = Vec::new();
    let game_manifest = root.join("game/Cargo.toml");

    for (index, (surface, package)) in worlds.iter().enumerate() {
        if surface::drawer(package).is_some() {
            continue;
        }
        let dir = world_dirs.get(surface).ok_or_else(|| {
            format!("missing resolved directory for world {package} (surface {surface:?})")
        })?;
        match world_audit::resolve_renderer_policy(dir, package)? {
            WorldRendererPolicy::None => continue,
            WorldRendererPolicy::Baked => {}
        }

        let file = world_audit::shader_bundle_filename(index);
        let dest = crate_dir.join(&file);
        let meta = crate_dir.join(format!("world-{index}.meta.json"));
        let manifest_for_bake = if dir.starts_with(root.join("game")) {
            game_manifest.clone()
        } else {
            dir.join("Cargo.toml")
        };
        let bake_command = |mode: &str| {
            let mut cmd = Command::new("cargo");
            cmd.args(["run", "--locked", "--manifest-path"])
                .arg(&manifest_for_bake)
                .args(["-p", package, "--example", "bake_shaders", "--", mode])
                .env_remove("CARGO_ENCODED_RUSTFLAGS");
            cmd
        };
        let run = |cmd: &mut Command| -> Result<bool> {
            cmd.status()
                .map(|status| status.success())
                .map_err(|e| format!("failed to run {cmd:?}: {e}").into())
        };

        let mut bake = bake_command("--contract");
        bake.arg(bake_target).arg(&dest).arg("--meta").arg(&meta);
        let mut verify = bake_command("--verify");
        verify.arg(bake_target).arg(&dest);

        if world_audit::world_requires_assets(dir, package)? {
            let asset_file = world_audit::asset_bundle_filename(index);
            let path = crate_dir.join(&asset_file);
            reject_if!(!run(bake_command("--bake-assets").arg(&path))? =>
                "baking multi-family assets for {package} failed");
            let bytes = fs::read(&path)
                .map_err(|e| format!("cannot read asset bundle {}: {e}", path.display()))?;
            world_audit::verify_asset_bundle_magic(&bytes, package, &path)?;
            bundles.push(bytes);
            baked_assets.insert(surface.clone(), asset_file);
            for cmd in [&mut bake, &mut verify] {
                cmd.arg("--assets").arg(&path);
            }
        }

        reject_if!(!run(&mut bake)? => "baking Metal shaders for {package} ({bake_target}) failed");
        world_audit::require_verifier_success(run(&mut verify)?, package, bake_target, &dest)?;

        let bytes = fs::read(&dest)
            .map_err(|e| format!("cannot read verified shader bundle {}: {e}", dest.display()))?;
        bundles.push(bytes);
        baked.insert(surface.clone(), file);
    }
    Ok((baked, baked_assets, bundles))
}

/// Writes the crate an app's world archive is built from under `out`: the
/// world table, linking `exact-apple-world` and the packages the app's
/// `worlds` names and nothing else (A8). Each package is found among the
/// app's own path dependencies, whose `[patch]` tables the crate keeps; one
/// the app does not list is refused by name. Answers the crate's manifest.
#[cfg(test)]
pub(super) fn table_crate(
    root: &Path,
    app_dir: &Path,
    worlds: &BTreeMap<String, String>,
    out: &Path,
) -> Result<PathBuf> {
    table_crate_with_dirs(root, app_dir, worlds, &Default::default(), out)
        .map(|(manifest, _)| manifest)
}

/// The crates that an app's rows name, for the manifest of a generated crate that links them.
pub(super) struct Linked {
    pub dirs: BTreeMap<String, PathBuf>,
    pub dependencies: toml::Table,
    /// The checkout, by the path that the app's own crates give it.
    pub engine: PathBuf,
    /// The app's `[patch]` tables.
    pub patches: toml::Table,
    /// Starts resolution from the versions that the app or the games chose, so that the crates
    /// resolve offline (LLP 1221.000 D1.2, D3.3).
    pub lock: Option<PathBuf>,
}

pub(super) fn linked(
    root: &Path,
    app_dir: &Path,
    worlds: &BTreeMap<String, String>,
) -> Result<Linked> {
    // Cargo reads a path in the crates written here from their own folders.
    let app_dir = &std::path::absolute(app_dir)?;
    let app_manifest = app_dir.join("Cargo.toml");
    let app: toml::Value = if app_manifest.is_file() {
        let text = fs::read_to_string(&app_manifest)
            .map_err(|e| format!("cannot read {}: {e}", app_manifest.display()))?;
        toml::from_str(&text)
            .map_err(|e| format!("cannot parse {}: {e}", app_manifest.display()))?
    } else {
        toml::Value::Table(toml::map::Map::new())
    };
    let game_dir = root.join("game");
    let game_ws: toml::Value = fs::read_to_string(game_dir.join("Cargo.toml"))
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()));
    let mut world_dirs = BTreeMap::new();
    // Cargo distinguishes paths through a game's engine link from the real
    // checkout. Keep the game's spelling only when it names this SDK's crate.
    let sdk_world = root.join("apple/world");
    let targets = app.get("target").and_then(toml::Value::as_table);
    let own = package_name(&app);
    let linked = worlds.values().any(|name| Some(name.as_str()) == own);
    let mut engine: Option<PathBuf> = std::iter::once(&app)
        .chain(targets.into_iter().flat_map(|t| t.values()))
        .filter(|_| linked)
        .filter_map(|t| dependency(t, app_dir, "exact-apple-world"))
        .find(|path| matches!((path.canonicalize(), sdk_world.canonicalize()), (Ok(a), Ok(b)) if a == b))
        .map(|path| path.ancestors().nth(2).unwrap().into());
    let mut dependencies = toml::map::Map::new();
    let game_member_dir = |package: &str| -> Option<PathBuf> {
        let members = game_ws.get("workspace")?.get("members")?.as_array()?;
        for rel in members.iter().filter_map(|v| v.as_str()) {
            let candidate = game_dir.join(rel);
            let text = fs::read_to_string(candidate.join("Cargo.toml")).ok()?;
            let doc: toml::Value = toml::from_str(&text).ok()?;
            return_if!(package_name(&doc) == Some(package) => Some(candidate));
        }
        None
    };
    for (surface, row) in worlds {
        if surface.starts_with(exact_shader_build::SHADER) {
            continue;
        }
        let drawer = surface::drawer(row);
        let key = if drawer.is_some() {
            "surfaces"
        } else {
            "worlds"
        };
        let package =
            &drawer.map_or_else(|| row.clone(), |(krate, _)| surface::package(&app, krate));
        reject_if!(package == TABLE_PACKAGE || package == "exact-apple-world" =>
            "{key}.{surface} names {package}, which is reserved for the generated world table; fix: name your own Cargo package");
        let dir = if own == Some(package.as_str()) {
            app_dir.to_path_buf()
        } else {
            dependency(&app, app_dir, package)
                .or_else(|| dependency(game_ws.get("workspace")?, &game_dir, package))
                .or_else(|| game_member_dir(package))
                .ok_or_else(|| {
                    let why = format!(
                        "{key}.{surface} names {package}, which neither {} nor game/Cargo.toml lists as a path dependency; fix: add {package} with its path to the app's [dependencies] or game/Cargo.toml",
                        app_manifest.display()
                    );
                    crate::Failure::Findings(vec![
                        Diagnostic::new(ids::CHECK_FINDING, why).actual(key)
                    ])
                })?
        };
        world_dirs.insert(surface.clone(), dir.clone());
        let mut dep = toml::map::Map::new();
        dep.insert("path".into(), dir.display().to_string().into());
        if drawer.is_some() {
            engine = engine.or_else(|| surface::engine(root, &dir));
        } else {
            dep.insert("default-features".into(), toml::Value::Boolean(false));
        }
        dependencies.insert(package.clone(), toml::Value::Table(dep));
    }
    let engine = engine.unwrap_or_else(|| root.into());
    let lock = [app_dir.join("Cargo.lock"), root.join("game/Cargo.lock")]
        .into_iter()
        .find(|p| p.is_file());
    Ok(Linked {
        dirs: world_dirs,
        dependencies,
        engine,
        patches: patches(&app, app_dir),
        lock,
    })
}

fn table_crate_with_dirs(
    root: &Path,
    app_dir: &Path,
    worlds: &BTreeMap<String, String>,
    shaders: &exact_surface_build::shader::Shaders,
    out: &Path,
) -> Result<(PathBuf, BTreeMap<String, PathBuf>)> {
    let Linked {
        dirs: mut world_dirs,
        mut dependencies,
        engine,
        patches,
        lock,
    } = linked(root, app_dir, worlds)?;
    if shaders.rows().next().is_some() {
        use exact_surface_build::shader::{SHADERS, SHADERS_PACKAGE};
        let dir = std::path::absolute(out.join(SHADERS))?;
        shaders.write(&engine, &dir)?;
        dependencies.insert(
            SHADERS_PACKAGE.into(),
            exact_surface_build::path_dependency(&dir),
        );
        for (name, _) in shaders.rows() {
            world_dirs.insert(name, dir.clone());
        }
    }
    let host = engine.join("apple/world");
    let mut dep = toml::map::Map::new();
    dep.insert("path".into(), host.display().to_string().into());
    if surface::has_drawer(worlds) {
        dep.insert("features".into(), vec!["surface"].into());
        if !has_game(worlds) {
            dep.insert("default-features".into(), toml::Value::Boolean(false));
        }
    }
    dependencies.insert("exact-apple-world".into(), toml::Value::Table(dep));
    let manifest = toml::toml! {
        [workspace]

        [package]
        name = TABLE_PACKAGE
        version = "0.1.0"
        edition = "2021"
        publish = false

        [lib]
        path = "lib.rs"
        crate-type = ["staticlib"]

        [profile.release]
        overflow-checks = true
        panic = "unwind"
        codegen-units = 1
    };
    let mut manifest = toml::Value::Table(manifest);
    let fields = manifest.as_table_mut().expect("a table");
    fields.insert("dependencies".into(), toml::Value::Table(dependencies));
    if !has_game(worlds) {
        // `ld -r` keeps every symbol that Rust leaves in the archive.
        fields["profile"]["release"]
            .as_table_mut()
            .expect("a table")
            .insert("lto".into(), "fat".into());
    }
    if !patches.is_empty() {
        fields.insert("patch".into(), toml::Value::Table(patches));
    }
    let dir = out.join("world-table");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
    fs::write(dir.join("Cargo.toml"), written)?;
    fs::write(dir.join("lib.rs"), table_source(worlds)?)?;
    if let Some(lock) = lock {
        surface::refresh_lock(&lock, &dir)?;
    }
    Ok((dir.join("Cargo.toml"), world_dirs))
}

/// Darwin `ld -r` platform tuple for an Apple Rust target triple:
/// `(arch, ld_platform, min_version, sdk_name)`.
#[cfg(any(target_os = "macos", test))]
fn darwin_platform(
    target: &str,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match target {
        "aarch64-apple-ios" => Some(("arm64", "ios", "16.0", "iphoneos")),
        "aarch64-apple-ios-sim" => Some(("arm64", "ios-simulator", "16.0", "iphonesimulator")),
        "aarch64-apple-darwin" => Some(("arm64", "macos", "13.0", "macosx")),
        "x86_64-apple-darwin" => Some(("x86_64", "macos", "13.0", "macosx")),
        _ => None,
    }
}

/// Builds the `xcrun ld -r` arguments that prelink a generated staticlib into a
/// single relocatable Mach-O object that takes and exports what `select` says, such
/// as a world's `_exact_world_*` (LLP 1221.000 D3.3), hiding its internal `std`,
/// allocator, and `panic_unwind`/`rust_eh_personality` symbols from root UI archives.
#[cfg(any(target_os = "macos", test))]
fn ld_r_args(
    archive: &Path,
    isolated: &Path,
    select: &[&str],
    arch: &str,
    platform: &str,
    min_version: &str,
    sdk_version: &str,
) -> Vec<String> {
    let mut args = strings(&[
        "ld",
        "-r",
        "-arch",
        arch,
        "-platform_version",
        platform,
        min_version,
        sdk_version,
    ]);
    args.extend(strings(select));
    args.extend(strings(&[
        &archive.display().to_string(),
        "-o",
        &isolated.display().to_string(),
    ]));
    args
}

pub(super) fn xcrun(args: &[impl AsRef<std::ffi::OsStr>], paths: &[&Path]) -> Result<String> {
    let tool = args[0].as_ref();
    let output = crate::tool_command("xcrun")
        .args(args)
        .args(paths)
        .output()
        .map_err(|e| Failure::environment(format!("cannot run xcrun {tool:?}: {e}")))?;
    reject_if!(!output.status.success() =>
        "xcrun {tool:?} failed ({}) on {paths:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim());
    String::from_utf8(output.stdout)
        .map_err(|e| format!("invalid xcrun {tool:?} output: {e}").into())
}

/// Write `isolated` and answer the names it exports. Without `minimum` it takes the oldest
/// system that Exact supports.
#[cfg(target_os = "macos")]
pub(super) fn prelink(
    archive: &Path,
    target: &str,
    minimum: Option<&str>,
    select: &[&str],
    isolated: &Path,
) -> Result<BTreeSet<String>> {
    let_or_return!(Some((arch, platform, min_version, sdk_name)) = darwin_platform(target) =>
        Err(format!("unsupported Darwin platform target: {target}").into()));
    let min_version = minimum.unwrap_or(min_version);
    let sdk_version = xcrun(&["--sdk", sdk_name, "--show-sdk-version"], &[])
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| min_version.into());
    let args = ld_r_args(
        archive,
        isolated,
        select,
        arch,
        platform,
        min_version,
        sdk_version.trim(),
    );
    xcrun(&args, &[])?;
    let symbols = xcrun(&["nm", "-gU", "-j", "--no-llvm-bc"], &[isolated])?;
    Ok(symbols.lines().map(str::to_owned).collect())
}

/// Check the original names, then the actual isolated artifact (LLP 1225.002 D2–D3), which
/// exports what the `declared` headers do.
fn isolate_symbols(
    archive: &Path,
    target: &str,
    out_dir: &Path,
    verified_bundles: &[Vec<u8>],
    world_dirs: &[PathBuf],
    declared: &str,
) -> Result<PathBuf> {
    let symbols = xcrun(
        &["llvm-nm", "--defined-only", "--demangle", "--no-llvm-bc"],
        &[archive],
    );
    #[cfg(target_os = "macos")]
    let symbols = symbols.or_else(|_| xcrun(&["nm", "-U", "--no-llvm-bc"], &[archive]));
    world_audit::audit_archive_symbols(&symbols?)?;
    #[cfg(target_os = "macos")]
    let isolated = out_dir.join("world-table-isolated.o");
    #[cfg(target_os = "macos")]
    let exports = {
        let select = ["-exported_symbol", "_exact_world_*", "-force_load"];
        prelink(archive, target, None, &select, &isolated)?
    };
    #[cfg(not(target_os = "macos"))]
    let (isolated, exports) = isolate_by_renaming(archive, target, out_dir)?;
    let expected = world_audit::expected_world_exports(declared)?;
    world_audit::verify_isolated_exports(&exports, &expected)?;

    let obj_bytes = fs::read(&isolated).map_err(|e| {
        format!(
            "cannot read isolated world object {}: {e}",
            isolated.display()
        )
    })?;
    let excluded = world_audit::find_embedded_ranges(&obj_bytes, verified_bundles);
    let owned_markers = world_audit::derive_world_dev_markers(world_dirs);
    let marker_refs: Vec<&str> = owned_markers.iter().map(String::as_str).collect();
    world_audit::audit_object_bytes(&obj_bytes, &excluded, &marker_refs)?;

    Ok(isolated)
}

// macOS releases keep line tables for dsymutil. Run LTO before ld -r
// force-loads the archive so unused crate code never reaches the prelink.
// Every world unwinds, whatever the app's Cargo configuration says, so that a
// panic ends its session and not the app.
fn world_release_cargo_configs(target: &str, debug_info: bool) -> &'static [&'static str] {
    const LINES: &str = "profile.release.debug=\"line-tables-only\"";
    const KEEP_SYMBOLS: &str = "profile.release.strip=false";
    const UNWIND: &str = "profile.release.panic=\"unwind\"";
    if !debug_info {
        &[UNWIND]
    } else if target.ends_with("-darwin") {
        &[UNWIND, LINES, KEEP_SYMBOLS, "profile.release.lto=\"fat\""]
    } else {
        &[UNWIND, LINES, KEEP_SYMBOLS]
    }
}

/// Baking writes the table, fonts and shader bundles on every save. Keep
/// unchanged inputs at their old write times so Cargo can skip the final LTO.
fn stable_table(
    generated: &Path,
    dir: &Path,
    worlds: &BTreeMap<String, String>,
    bundles: impl Iterator<Item = String>,
) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let lock = generated.join(surface::APP_LOCK);
    if lock.is_file() {
        surface::refresh_lock(&lock, dir)?;
    }
    let mut sources = BTreeSet::from(["Cargo.toml".to_owned(), "lib.rs".to_owned()]);
    if surface::has_drawer(worlds) {
        sources.insert(surface::FONTS.to_owned());
        for (index, row) in worlds.values().enumerate() {
            if surface::drawer(row).is_some() {
                sources.insert(surface::shader_file(index));
            }
        }
    }
    sources.extend(bundles);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let bundle = (name.starts_with("world-") || name.starts_with("surface-"))
            && (name.ends_with(".shaders") || name.ends_with(".assets"));
        if (name == surface::FONTS || bundle) && !sources.contains(name.as_ref()) {
            fs::remove_file(entry.path())?;
        }
    }
    for name in sources {
        let path = dir.join(&name);
        let bytes = fs::read(generated.join(name))?;
        if !fs::read(&path).is_ok_and(|old| old == bytes) {
            fs::write(path, bytes)?;
        }
    }
    Ok(dir.join("Cargo.toml"))
}

#[derive(Default)]
pub(super) struct ArchiveOptions {
    pub debug_info: bool,
    pub snapshot_capture: bool,
    pub keep: bool,
}

fn archive_flags(
    app_dir: &Path,
    worlds: &BTreeMap<String, String>,
    target: &str,
    snapshot_capture: bool,
) -> Result<(Vec<&'static str>, bool)> {
    let contacts = if target.contains("apple-ios") {
        let manifest = contract::Manifest::read(app_dir).map_err(Failure::check)?;
        contact_surfaces(app_dir, &manifest.json, worlds)
            .map_err(|error| Failure::Admission(vec![error]))?
    } else {
        BTreeMap::new()
    };
    let mut extra_flags = vec!["--cfg=exact_baked_shaders"];
    if snapshot_capture {
        extra_flags.push("--cfg=exact_world_snapshot");
    }
    let two_contacts = !contacts.is_empty();
    if two_contacts {
        extra_flags.push("--cfg=exact_game_two_contacts");
    }
    if contacts.values().any(|&limit| limit == 16) {
        extra_flags.push("--cfg=exact_game_multi_touch");
    }
    Ok((extra_flags, two_contacts))
}

pub(super) fn build_archive_with_options(
    root: &Path,
    app_dir: &Path,
    (worlds, given): (&BTreeMap<String, String>, &surface::Given),
    target: &str,
    out_dir: &Path,
    options: ArchiveOptions,
) -> Result<PathBuf> {
    let ArchiveOptions {
        debug_info,
        snapshot_capture,
        keep,
    } = options;
    let (manifest, world_dirs) =
        table_crate_with_dirs(root, app_dir, worlds, &given.shaders, out_dir)?;
    let crate_dir = manifest.parent().unwrap();
    let (baked, baked_assets, mut verified_bundles) =
        bake_and_verify_world_shaders(root, worlds, &world_dirs, target, crate_dir)?;
    let lock = crate_dir.join(surface::APP_LOCK);
    let lock = lock.is_file().then_some(lock.as_path());
    let surfaces = surface::bake(
        root,
        (worlds, given),
        &world_dirs,
        lock,
        world_audit::bake_target_name(target)?,
        crate_dir,
    )?;
    verified_bundles.extend(surfaces);
    if !baked.is_empty() {
        fs::write(
            crate_dir.join("lib.rs"),
            table_source_with_shaders(worlds, &baked, &baked_assets)?,
        )?;
    }
    let (extra_flags, two_contacts) = archive_flags(app_dir, worlds, target, snapshot_capture)?;
    let rustflags = world_audit::merged_encoded_rustflags(
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
        &extra_flags,
    );
    let manifest = if keep {
        let bundles = baked.into_values().chain(baked_assets.into_values());
        stable_table(crate_dir, &out_dir.join("world-link"), worlds, bundles)?
    } else {
        manifest
    };
    let manifest_str = manifest.display().to_string();
    let mut cargo_args = strings(&[
        "build",
        "--manifest-path",
        &manifest_str,
        "--release",
        "--target",
        target,
        "--message-format=json-render-diagnostics",
    ]);
    let editor = given.editor && surface::has_drawer(worlds);
    if editor {
        cargo_args.extend(strings(&["--features", "exact-apple-world/editor"]));
    }
    if given.capture {
        cargo_args.extend(strings(&["--features", "exact-apple-world/capture"]));
    }
    for config in world_release_cargo_configs(target, debug_info) {
        cargo_args.extend(strings(&["--config", config]));
    }
    let target_sub = if snapshot_capture {
        "world-target-snap"
    } else if debug_info {
        "world-target-dbg"
    } else {
        "world-target"
    };
    let output = Command::new("cargo")
        .args(&cargo_args)
        .env("CARGO_TARGET_DIR", out_dir.join(target_sub))
        .env("CARGO_ENCODED_RUSTFLAGS", &rustflags)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("failed to spawn cargo for the world table: {e}"))?;
    reject_if!(!output.status.success() =>
        "the world table for {target} did not build (Cargo's output is above); fix: each package a worlds row names exports `pub fn {ENTRY}`, an `exact_apple_world::WorldMake`");
    // Cargo names the archive it wrote, so no path inside the target directory is assumed.
    let name = TABLE_PACKAGE.replace('-', "_");
    let archive = core_product::archives(&String::from_utf8_lossy(&output.stdout), &name)
        .next()
        .ok_or_else(|| "Cargo did not report the world archive")?;
    let dirs: Vec<_> = world_dirs.into_values().collect();
    let snapshot = include_str!("../../../world/include/exact_world_snapshot.h");
    let declared: String = [
        (true, header()),
        (snapshot_capture, snapshot),
        (two_contacts, contact_header()),
        (surface::has_drawer(worlds), surface::header()),
        (given.capture, surface::CAPTURE_HEADER),
        (editor, surface::EDITOR_HEADER),
    ]
    .into_iter()
    .filter_map(|(selected, header)| selected.then_some(header))
    .collect();
    isolate_symbols(
        &archive,
        target,
        out_dir,
        &verified_bundles,
        &dirs,
        &declared,
    )
}

const PRIVATE_PREFIX: &str = "_xworld$";

/// Archive members must still resolve each other's definitions. Hide those names
/// at the final link and check the result before stripping or signing.
pub fn link_swift_product(
    args: &mut Vec<String>,
    out: &Path,
    executable: &Path,
    worlds: bool,
) -> Result<()> {
    if cfg!(target_os = "macos") || !worlds {
        return native_views::link_with_runtime(args, executable, |args| run_swift(args, out));
    }
    set_world_exports(args);
    run_swift(args, out)?;
    let globals = xcrun(&["llvm-nm", "-gU", "-j"], &[executable])?;
    verify_world_link(&globals)
}

fn set_world_exports(args: &mut Vec<String>) {
    // ld64.lld refuses a mix of export and hide lists. A release with a
    // provider can already have an export list, even an empty one.
    if let Some(i) = args
        .windows(2)
        .position(|pair| pair == ["-Xlinker", "-no_exported_symbols"])
    {
        args.splice(
            i..i + 2,
            swift_args("-Xlinker", ["-exported_symbol", "_main"]),
        );
    }
    if args.iter().any(|arg| arg == "-exported_symbol") {
        args.extend(swift_args(
            "-Xlinker",
            ["-exported_symbol", "_exact_world_mount"],
        ));
    } else {
        args.extend(world_link_flags());
    }
}

fn world_link_flags() -> Vec<String> {
    swift_args(
        "-Xlinker",
        ["-unexported_symbol", &format!("{PRIVATE_PREFIX}*")],
    )
    .collect()
}

fn verify_world_link(globals: &str) -> Result<()> {
    if let Some(leak) = globals.lines().find(|s| s.starts_with(PRIVATE_PREFIX)) {
        return Err(format!("linked app exports private world symbol {leak}. Check that the linker honors -unexported_symbol.").into());
    }
    reject_if!(!globals.lines().any(|s| s == "_exact_world_mount") =>
        "linked app is missing _exact_world_mount. Check the world archive and link flags.");
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn archive_globals(archive: &Path) -> Result<BTreeSet<String>> {
    let nm = xcrun(
        &["llvm-nm", "-gU", "-j", "--no-llvm-bc", "--print-file-name"],
        &[archive],
    )?;
    parse_archive_globals(&format!("{}:", archive.display()), &nm)
}

/// Keep the member prefix separate so a colon at the end of a symbol survives.
#[cfg(any(not(target_os = "macos"), test))]
fn parse_archive_globals(archive: &str, defined: &str) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for line in defined.lines().filter(|line| !line.is_empty()) {
        let name = line
            .strip_prefix(archive)
            .and_then(|rest| rest.split_once(": "))
            .map(|(_, name)| name)
            .ok_or_else(|| format!("unexpected llvm-nm line for the world archive: {line:?}"))?;
        reject_if!(name.is_empty() || name.contains(char::is_whitespace) || name.contains('#') =>
            "world archive symbol {name:?} cannot be renamed for isolation");
        names.insert(name.to_owned());
    }
    Ok(names)
}

/// ld64.lld lacks ld -r. Rename definitions and references together, keeping
/// each full original name to distinguish symbols such as _foo and xfoo.
#[cfg(not(target_os = "macos"))]
fn isolate_by_renaming(
    archive: &Path,
    target: &str,
    out_dir: &Path,
) -> Result<(PathBuf, BTreeSet<String>)> {
    let names = archive_globals(archive)?;
    let map = out_dir.join("world-table-renames.txt");
    fs::write(&map, rename_map(&names)).map_err(|e| format!("write {}: {e}", map.display()))?;
    let isolated = out_dir.join("libworld-table-isolated.a");
    let redefine = format!("--redefine-syms={}", map.display());
    xcrun(&["llvm-objcopy", &redefine], &[archive, &isolated])?;
    let exports = public_exports(archive_globals(&isolated)?, &names)
        .map_err(|e| format!("isolating the world for {target}: {e}"))?;
    Ok((isolated, exports))
}

#[cfg(any(not(target_os = "macos"), test))]
fn rename_map(names: &BTreeSet<String>) -> String {
    let mut out = String::with_capacity(names.len() * 48);
    for from in names.iter().filter(|s| !s.starts_with("_exact_world_")) {
        let _ = writeln!(out, "{from} {PRIVATE_PREFIX}{from}");
    }
    out
}

/// Account for each planned rename exactly. An unknown prefixed name is a leak.
#[cfg(any(not(target_os = "macos"), test))]
fn public_exports(
    mut actual: BTreeSet<String>,
    names: &BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let mut renamed = String::with_capacity(64);
    for name in names.iter().filter(|s| !s.starts_with("_exact_world_")) {
        renamed.clear();
        renamed.push_str(PRIVATE_PREFIX);
        renamed.push_str(name);
        reject_if!(!actual.remove(&renamed) =>
            "missing renamed world symbol {name}. Check llvm-objcopy output.");
    }
    Ok(actual)
}

#[cfg(test)]
#[path = "world_tests.rs"]
mod tests;
