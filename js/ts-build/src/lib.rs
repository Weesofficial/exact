//! Native TypeScript type-checking, bundling, and origin-aware admission (LLP 1207 D3).
#![forbid(unsafe_code)]

mod admit;
pub mod calls;
pub mod check;
mod collected;
mod define;
pub mod direct;
mod local;
mod maps;
pub use maps::{MapWriter, SourceMap};
mod native;
pub use native::{
    actor_product, native_product, native_product_with_map, stateless_product_with_direct,
};
mod snapshot;
mod web;
pub use admit::{admit_bundle_with_origins, BundleSource, ExportClause};
pub use collected::check_collected_with_direct;
pub use define::{define_args, PublicEnv};
use exact_js_admit::secrets;
/// The names the account door keeps, which `exact:secrets` cannot take, and the refusal of a
/// presence policy on a host that applies none.
pub use exact_js_admit::secrets::{secret_store, unapplied_policy, Reservations};
pub use exact_js_admit::{app_grant_export, check_app_grants, GrantExport, GrantedCapabilities};
pub use local::bundle_local_esm;
pub use snapshot::watch_hoisted_inputs;
pub use web::{bundle_app_sources, factory_esm, AppBundleCache, Factory, RustBuild, RustModule};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output as ProcessOutput};
use std::{env, fmt, fs};

pub const TOOLS_DIR_ENV: &str = "EXACT_TS_TOOLS_DIR";
/// The checker that replaces the pinned `tsc`: a path, or a name on `PATH`.
pub const CHECKER_ENV: &str = "EXACT_TS_CHECKER";
pub const TOOLS_CACHE_SUBDIR: &str = "esbuild-0.28.2-tsc-7.0.2";
pub const TARGET_ECMASCRIPT_EDITION: &str = "es2020";
pub const BUNDLE_FILENAME: &str = "app.bundle.mjs";
const MAP: &str = "app.bundle.mjs.map";
pub const MANIFEST_FILENAME: &str = "app.bundle.json";
pub const BYTECODE_FILENAME: &str = "app.ibc";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tools {
    bundler: PathBuf,
    checker: PathBuf,
}

impl Tools {
    /// The same pinned bundler used to compile the application.
    pub fn bundler(&self) -> &Path {
        &self.bundler
    }

    pub fn resolve() -> Result<Self, BuildError> {
        let var = |k| env::var(k).ok().filter(|v| !v.is_empty());
        let tools = if let Some(dir) = var(TOOLS_DIR_ENV) {
            Self::resolve_in(Path::new(&dir))?
        } else {
            let rel = Path::new("exact/ts-tools").join(TOOLS_CACHE_SUBDIR);
            let dir = var("XDG_CACHE_HOME")
                .map(|d| PathBuf::from(d).join(&rel))
                .filter(|p| p.is_dir())
                .or_else(|| {
                    var("HOME")
                        .or_else(|| var("USERPROFILE"))
                        .map(|h| PathBuf::from(h).join(".cache").join(&rel))
                })
                .ok_or_else(|| missing_tools("no cache directory"))?;
            Self::resolve_in(&dir)?
        };
        match var(CHECKER_ENV) {
            Some(checker) => tools.with_checker(Path::new(&checker)),
            None => Ok(tools),
        }
    }

    /// The native checker the build runs and digests.
    pub fn checker(&self) -> &Path {
        &self.checker
    }

    /// The tools in `dir`, or in the versioned folder that the installer makes in it.
    pub fn resolve_in(dir: &Path) -> Result<Self, BuildError> {
        let versioned = dir.join(TOOLS_CACHE_SUBDIR);
        let dir = if versioned.is_dir() { &versioned } else { dir };
        let executable = |name: &Path| -> Option<PathBuf> {
            let path = dir.join(name).with_extension(env::consts::EXE_EXTENSION);
            path.canonicalize().ok().filter(|path| path.is_file())
        };
        let missing =
            |name: &str| missing_tools(&format!("missing {name} under {}", dir.display()));
        // An installed `typescript` package links `bin/tsc` to a Node launcher
        // for its platform package's binary. Run and digest that binary itself:
        // the check admits only the standard library files beside the checker.
        let platform = platform_checker();
        Ok(Self {
            bundler: executable(Path::new("bin/esbuild")).ok_or_else(|| missing("bin/esbuild"))?,
            checker: executable(Path::new("lib/tsc"))
                .or_else(|| executable(&platform))
                .or_else(|| executable(Path::new("bin/tsc")))
                .ok_or_else(|| missing(&format!("lib/tsc, {} or bin/tsc", platform.display())))?,
        })
    }

    /// Check with the program at `checker`, a path or a name on `PATH`, instead of
    /// the pinned `tsc`. A program named `bun` runs `bun check`.
    pub fn with_checker(mut self, checker: &Path) -> Result<Self, BuildError> {
        self.checker = check::find(checker)?;
        Ok(self)
    }
}

/// The checker in TypeScript's package for this host, named by Node's
/// `process.platform` and `process.arch`.
fn platform_checker() -> PathBuf {
    let os = match env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        os => os,
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        "loongarch64" => "loong64",
        "powerpc64" => "ppc64",
        arch => arch,
    };
    Path::new("node_modules/@typescript")
        .join(format!("typescript-{os}-{arch}"))
        .join("lib/tsc")
}

fn missing_tools(reason: &str) -> BuildError {
    BuildError::new(
        "contract-ts-tools-missing",
        format!("{reason}; set `{TOOLS_DIR_ENV}` to the folder that holds `{TOOLS_CACHE_SUBDIR}`"),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildMode {
    Release,
    Development { skip_typecheck: bool },
}

#[derive(Clone, Debug)]
pub struct BuildRequest<'a> {
    pub app_dir: &'a Path,
    pub entry_file: &'a str,
    pub contract_dts: &'a str,
    pub expected_sources: &'a [String],
    pub dep_root: Option<&'a Path>,
    pub grants: GrantedCapabilities,
    pub mode: BuildMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDigest {
    pub name: String,
    pub version: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDigests {
    pub bundler: ToolDigest,
    pub checker: Option<ToolDigest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleRecord {
    pub path: String,
    pub origin: String,
    pub bytes_in_output: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub format_version: u32,
    pub ecmascript_edition: String,
    pub exports: Vec<String>,
    pub export_range: Option<std::ops::Range<usize>>,
    pub modules: Vec<ModuleRecord>,
    pub uses_intl: bool,
    /// Defined key names only: NODE_ENV, then sorted declared public keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defined_env: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runtime_keys: BTreeMap<String, usize>,
    pub bundle_sha256: String,
    pub tools: ToolDigests,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdmitCounts {
    pub sourcemap_lines: usize,
    pub admit_segments: usize,
    pub admit_bytes: usize,
    pub prelude_bytes: usize,
    pub intl_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltBundle {
    grants: GrantedCapabilities,
    // A retained import can have no grants. Its carrier will refuse to load it.
    fetch: Option<Vec<String>>,
    secrets: Option<Vec<String>>,
    /// The `net.websocket` lines, if the bundle opens a socket. They select the host's transport.
    sockets: Option<Vec<String>>,
    direct_app: bool,
    direct_table: bool,
    direct_trailer: exact_js_api::direct::DirectTrailer,
    pub bundle_mjs: BundleSource,
    pub manifest: BundleManifest,
    pub manifest_json: String,
    pub counts: AdmitCounts,
}

impl BuiltBundle {
    pub fn needs_host_capabilities(&self) -> bool {
        self.grants != GrantedCapabilities::default()
            || self.fetch.is_some()
            || self.secrets.is_some()
            || self.direct_app
            || self.direct_table
            || self.manifest.exports.iter().any(|name| name == local::PUMP)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Location {
    pub file: PathBuf,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildError {
    pub code: &'static str,
    pub message: String,
    pub location: Option<Location>,
}

impl BuildError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            location: None,
        }
    }
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// One refusal with every reason. The first supplies the code and the place.
    fn joined(reasons: impl IntoIterator<Item = Self>) -> Option<Self> {
        let mut reasons = reasons.into_iter();
        let mut first = reasons.next()?;
        for reason in reasons {
            first.message += &format!("\n[{}] {}", reason.code, reason.message);
        }
        Some(first)
    }

    fn missing_tool(&self) -> bool {
        self.code.starts_with("toolchain.") || self.code == "contract-ts-tools-missing"
    }
}

impl From<BuildError> for String {
    fn from(error: BuildError) -> Self {
        error.message
    }
}

impl From<std::io::Error> for BuildError {
    fn from(e: std::io::Error) -> Self {
        Self::new("contract-ts-io", e.to_string())
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for BuildError {}

/// The refusal of a machine that cannot start one of the tools.
pub fn cannot_start(tool: &Path, error: std::io::Error) -> BuildError {
    BuildError::new(
        "toolchain.execute",
        format!("Cannot start {}. {error}", tool.display()),
    )
}

/// Check and admit an app from one snapshot. Development mode can explicitly
/// skip the check through the build request.
///
/// ```compile_fail
/// use exact_js_ts_build::bundle_and_admit;
/// ```
pub fn build(tools: &Tools, req: &BuildRequest<'_>) -> Result<BuiltBundle, BuildError> {
    build_with_output(tools, req, &|command| command.output())
}

pub type ToolOutput<'a> = dyn Fn(&mut Command) -> std::io::Result<ProcessOutput> + 'a;

/// Build with the caller's command runner, including the compiler version probes.
pub fn build_with_output(
    tools: &Tools,
    req: &BuildRequest<'_>,
    output: &ToolOutput<'_>,
) -> Result<BuiltBundle, BuildError> {
    build_with_public_env(tools, req, &PublicEnv::default(), output)
}

/// Build with explicit public configuration literals (LLP 1209.001 D1).
pub fn build_public_env(
    tools: &Tools,
    req: &BuildRequest<'_>,
    public_env: &PublicEnv,
) -> Result<BuiltBundle, BuildError> {
    build_with_public_env(tools, req, public_env, &|command| command.output())
}

/// Build public configuration with the caller's runner, including version probes.
pub fn build_with_public_env(
    tools: &Tools,
    req: &BuildRequest<'_>,
    public_env: &PublicEnv,
    output: &ToolOutput<'_>,
) -> Result<BuiltBundle, BuildError> {
    build_snapshot(tools, req, public_env, output, None)
}

/// Produce portable bytecode for callers without a stateless profile.
pub fn app_bytecode(
    app: &Path,
    contract_dts: &str,
    expected_sources: &[String],
    mode: BuildMode,
) -> Result<Vec<u8>, String> {
    app_bytecode_with_env(
        app,
        contract_dts,
        expected_sources,
        mode,
        &PublicEnv::default(),
        native::Publication::Shared,
        None,
        None,
    )
    .map(|(bytes, _)| bytes)
    .map_err(String::from)
}

/// Return the manifest alongside the bytecode for hosts that check its exports. With
/// `kept`, the bytecode carries the `secret.keep` lines no reserved name takes, for a host
/// with a secret store.
fn app_bytecode_with_env(
    app: &Path,
    contract_dts: &str,
    expected_sources: &[String],
    mode: BuildMode,
    env: &PublicEnv,
    publication: native::Publication,
    kept: Option<&secrets::Reservations>,
    direct: Option<&direct::DirectSurface>,
) -> Result<(Vec<u8>, String), BuildError> {
    let app = app.canonicalize()?;
    let request = BuildRequest {
        app_dir: &app,
        entry_file: "app.ts",
        contract_dts,
        expected_sources,
        dep_root: None,
        grants: Default::default(),
        mode,
    };
    native::product(&request, env, publication, None, kept, direct)
        .map(|(_, manifest, bytes)| (bytes, manifest))
        .map_err(|mut e| {
            e.message = format!("app.ts [{}]: {}", e.code, e.message);
            // The bundler's map gives a path in the app and a UTF-16 column. The admission has
            // already changed both for a file of `typescript.sources`.
            if let Some(at) = e.location.as_mut().filter(|at| at.file.is_relative()) {
                at.file = app.join(&at.file);
                check::column_in_bytes(at);
            }
            e
        })
}

/// Opt in to one application-level installation per package, searching the
/// app and then its ancestors. Other build paths retain their explicit root.
pub fn build_with_hoisted_packages(req: &BuildRequest<'_>) -> Result<BuiltBundle, BuildError> {
    build_app(req, &PublicEnv::default())
}

/// Resolve hoisted packages unless the caller selected a dependency root.
pub fn build_app(req: &BuildRequest<'_>, env: &PublicEnv) -> Result<BuiltBundle, BuildError> {
    build_snapshot(
        &Tools::resolve()?,
        req,
        env,
        &|command| command.output(),
        req.dep_root.is_none().then(snapshot::PackageRoots::default),
    )
}

fn build_snapshot(
    tools: &Tools,
    req: &BuildRequest<'_>,
    public_env: &PublicEnv,
    output: &ToolOutput<'_>,
    mut roots: Option<snapshot::PackageRoots>,
) -> Result<BuiltBundle, BuildError> {
    let snapshot = match &mut roots {
        Some(roots) => snapshot::copy_hoisted(req, roots)?,
        None => snapshot::copy(req)?,
    };
    build_staged(
        tools,
        req,
        public_env,
        output,
        roots.as_ref(),
        &snapshot,
        native::Publication::Shared,
        None,
    )
}

fn build_staged(
    tools: &Tools,
    req: &BuildRequest<'_>,
    public_env: &PublicEnv,
    output: &ToolOutput<'_>,
    roots: Option<&snapshot::PackageRoots>,
    snapshot: &snapshot::Snapshot,
    publication: native::Publication,
    direct: Option<&direct::DirectSurface>,
) -> Result<BuiltBundle, BuildError> {
    let stage = snapshot.path().canonicalize()?;
    let entry = snapshot::input(&stage, req.entry_file)?;
    let original = fs::read_to_string(&entry)?;
    let mut refused_grants = None;
    let (mut source, grants) = exact_js_admit::entry_source(&entry, &original, req.grants)
        .unwrap_or_else(|error| {
            let (line, col) = error.position(&original);
            let message = error.located(req.entry_file, &original);
            let mut refusal = BuildError::new("contract-ts-grants", message);
            refusal.location = Some(Location {
                file: req.app_dir.join(req.entry_file),
                line,
                col,
            });
            refused_grants = Some(refusal);
            // The other checks still run, without a grant and without this export.
            let mut source = original.clone();
            if source[error.range.clone()].starts_with("export") {
                let start = error.range.start;
                source.replace_range(start..start + "export".len(), "      ");
            }
            (source, GrantedCapabilities::default())
        });
    if local::enabled(&stage) {
        source.push_str(local::REEXPORT);
    }
    fs::write(&entry, &source)?;
    let skip = req.mode
        == (BuildMode::Development {
            skip_typecheck: true,
        });
    let mut types = public_env.declarations(&snapshot.work.env_reads, req.contract_dts)?;
    if snapshot.work.reader {
        if !publication.actor() {
            return Err(BuildError::new(
                "contract-ts-admission",
                "Use `exact:fetch` inside a dataActor source in a standalone Apple development app. For a complete response in a mutation, import `exact:http`.",
            ));
        }
        fs::write(
            stage.join("__exact_fetch.mjs"),
            include_str!("exact-fetch.mjs"),
        )?;
        fs::write(
            stage.join("__exact_decoder.mjs"),
            include_str!("stream-decoder.mjs"),
        )?;
    }
    if publication.actor() {
        fs::write(stage.join(ACTOR_GLOBALS), include_str!("exact-actor.mjs"))?;
    }
    // The file exports of a page can use its store, which no native bundle holds.
    if req.entry_file == "app.ts"
        && WEB_EXPORTS
            .iter()
            .any(|name| check::export_offset(&source, name).is_some())
    {
        types.to_mut().push_str(include_str!("web-storage.d.ts"));
    }
    let http = if publication.actor() {
        concat!(
            include_str!("exact-http-types.d.ts"),
            include_str!("exact-http-actor.d.ts")
        )
    } else {
        concat!(
            include_str!("exact-http-types.d.ts"),
            include_str!("exact-http.d.ts")
        )
    };
    if snapshot.work.direct_wildcard {
        return Err(BuildError::new(
            "contract-ts-direct",
            "Import direct functions from `exact:app` by name, as in `import { best } from \"exact:app\"`.",
        ));
    }
    let direct_trailer = if snapshot.work.runtime_direct_app || snapshot.work.runtime_table {
        if snapshot.work.runtime_table
            && !snapshot.work.runtime_direct_app
            && direct.is_none_or(|s| s.functions.is_empty())
        {
            return Err(BuildError::new(
                "contract-ts-direct",
                exact_js_api::direct::NO_DIRECT_TABLE_REFUSAL,
            ));
        }
        let Some(surface) = direct else {
            return Err(BuildError::new(
                "contract-ts-direct",
                "This host or app does not offer direct functions in app.rs; remove imports from `exact:app` and `exact:table`.",
            ));
        };
        direct::build_trailer(
            surface,
            &snapshot.work.direct_imports,
            snapshot.work.runtime_table,
        )
        .map_err(|msg| BuildError::new("contract-ts-direct", msg))?
    } else {
        Default::default()
    };
    let table_dts = direct
        .filter(|_| snapshot.work.table || snapshot.work.direct_app)
        .map(|s| direct::render_table_dts(&s.tables));
    let app_dts = direct
        .filter(|_| snapshot.work.direct_app)
        .map(|s| direct::render_app_dts(&s.functions));
    for (used, name, declarations) in [
        (snapshot.work.http, "exact-http.d.ts", http),
        (
            snapshot.work.secrets,
            "exact-secrets.d.ts",
            include_str!("exact-secrets.d.ts"),
        ),
        (
            table_dts.is_some(),
            "exact-table.d.ts",
            table_dts.as_deref().unwrap_or(""),
        ),
        (
            app_dts.is_some(),
            "exact-app.d.ts",
            app_dts.as_deref().unwrap_or(""),
        ),
    ] {
        if used && !skip {
            fs::write(stage.join(name), declarations)?;
            types
                .to_mut()
                .insert_str(0, &format!("/// <reference path=\"./{name}\" />\n"));
        }
    }
    fs::write(stage.join("app.contract.d.ts"), types.as_bytes())?;
    let attempt = |condition| {
        snapshot.work.package_condition.set(condition);
        let checker = (!skip)
            .then(|| {
                check::types(
                    &tools.checker,
                    &stage,
                    req,
                    &source,
                    output,
                    roots,
                    &snapshot.work,
                )
            })
            .transpose();
        let (checker, mut reasons) = match checker {
            Ok(checker) => (checker, vec![]),
            Err(error) if error.missing_tool() => return Err(error),
            Err(error) => (None, vec![error]),
        };
        let typed = reasons.is_empty();
        let built = bundle(
            tools,
            snapshot,
            req,
            public_env,
            grants,
            checker,
            typed,
            output,
            publication,
            direct.is_some(),
            direct_trailer.clone(),
        );
        match built {
            Ok(built) if typed => return Ok(built),
            Ok(built) => reasons.extend(built.bundle_mjs.native_error),
            Err(error) if typed || error.code != "contract-ts-bundle" => reasons.push(error),
            Err(error) => reasons.extend(unnamed(error, &reasons[0].message)),
        }
        Err(BuildError::joined(reasons).expect("a refusal"))
    };
    // A browser export may need a DOM, so it only replaces a default that
    // cannot be bundled.
    let built = attempt(None).or_else(|default| {
        if !publication.confined()
            || default.code != "contract-ts-bundle"
            || !stage.join("node_modules").is_dir()
        {
            return Err(default);
        }
        attempt(Some("browser")).map_err(|_| default)
    });
    if refused_grants.is_some() {
        let reasons = refused_grants.into_iter().chain(built.err());
        return Err(BuildError::joined(reasons).expect("a refusal"));
    }
    let mut built = built?;
    if built.fetch.is_some() || built.secrets.is_some() || built.sockets.is_some() {
        if let Some(export) = exact_js_admit::check_app_grants(&original)
            .map_err(|e| BuildError::new("contract-ts-grants", e.message))?
        {
            if let Some(fetch) = &mut built.fetch {
                *fetch = filter_native_fetch_grants(export.fetch);
                // These lines select the host's file sender, so only an app that names it carries them.
                if !fetch.is_empty() && built.bundle_mjs.contains("exactBodyFrom") {
                    fetch.extend(export.files);
                }
                // These tell a host that writes no reply to a file to refuse the app.
                if !fetch.is_empty() && built.bundle_mjs.contains("exactBodyTo") {
                    fetch.extend(export.write_files);
                }
            }
            built.secrets = built.secrets.map(|_| export.secrets);
            built.sockets = built.sockets.map(|_| export.sockets);
        }
    }
    Ok(built)
}

/// Drop web-only `net.fetch self` lines when collecting native `exact:http` grants.
/// Native hosts have no document origin; if `self` was the only line, `fetch` becomes
/// empty and `native.rs` refuses with the missing `net.fetch` error.
fn filter_native_fetch_grants(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .filter(|line| {
            let mut tokens = line.split_whitespace();
            !matches!(
                (tokens.next(), tokens.next(), tokens.next()),
                (Some("net.fetch"), Some("self"), None)
            )
        })
        .collect()
}

pub fn build_with_default_tools(req: &BuildRequest<'_>) -> Result<BuiltBundle, BuildError> {
    build(&Tools::resolve()?, req)
}

/// Compile an admitted [`BuiltBundle`] into verified `ibex3` `.ibc` bytecode (`LLP 1208` S1).
pub fn compile_to_ibc(built: &BuiltBundle) -> Result<Vec<u8>, BuildError> {
    refuse_secrets(built)?;
    compile_with_reservations(built, &Default::default())
}

fn refuse_secrets(built: &BuiltBundle) -> Result<(), BuildError> {
    if built.secrets.is_none() {
        return Ok(());
    }
    Err(BuildError::new(
        "contract-ts-admission",
        "This host cannot load `exact:secrets`. Remove the import from this target's entry.",
    ))
}

/// A caller with the full Contract and manifest must supply their reserved names.
pub fn compile_with_reservations(
    built: &BuiltBundle,
    reserved: &secrets::Reservations,
) -> Result<Vec<u8>, BuildError> {
    compile_ibc(built, reserved, false)
}

fn compile_ibc(
    built: &BuiltBundle,
    reserved: &secrets::Reservations,
    actor: bool,
) -> Result<Vec<u8>, BuildError> {
    let mut kept = Vec::new();
    if let Some(lines) = &built.secrets {
        let arena = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&arena, &built.bundle_mjs, oxc_span::SourceType::mjs()).parse();
        let links = secrets::Links {
            files: &Default::default(),
            modules: &[secrets::functions()],
        };
        kept = reserved
            .admit(
                lines,
                Default::default(),
                secrets::calls(&parsed.program, &links),
            )
            .map_err(|refusal| {
                let mut error = BuildError::new(refusal.id, refusal.message);
                error.location = refusal
                    .name
                    .and_then(|name| built.bundle_mjs.secret_sites.get(&name).cloned());
                error
            })?;
    }
    if let Some(err) = &built.bundle_mjs.native_error {
        return Err(err.clone());
    }
    let compiled = if let Some(export) = built.bundle_mjs.export() {
        let mut input = exact_js_ibex_compile::BundleInput::admit(
            &built.bundle_mjs,
            export.range.clone(),
            &export.bindings,
        )
        .map_err(|e| BuildError::new("contract-ts-bytecode", e.to_string()))?;
        if built.fetch.is_some() {
            input = input.with_http();
        }
        if built.secrets.is_some() {
            input = input.with_secrets();
        }
        if built.direct_app {
            input = input.with_direct_app();
        }
        if built.direct_table {
            input = input.with_tables();
        }
        exact_js_ibex_compile::compile_bundle(
            BUNDLE_FILENAME,
            &input,
            built.manifest.export_range.clone(),
        )
    } else {
        exact_js_ibex_compile::compile_module(BUNDLE_FILENAME, &built.bundle_mjs)
    };
    let requests = built.fetch.iter().chain(&built.sockets).flatten();
    let requests: Vec<_> = requests.cloned().collect();
    compiled
        .map(|module| {
            let module = module
                .with_grants(exact_js_prelude::stateless_grants(built.grants))
                .with_fetch_grants(&requests)
                .with_secret_grants(&kept)
                .with_direct_trailer(&built.direct_trailer);
            if built.bundle_mjs.runtime_keys.is_empty()
                && built.secrets.is_none()
                && built.direct_trailer.is_empty()
            {
                module.bytes
            } else if actor {
                module.confined_actor().bytes
            } else {
                module.confined_stateless().bytes
            }
        })
        .map_err(|e| BuildError::new("contract-ts-bytecode", e.to_string()))
}

#[derive(Deserialize)]
struct Metafile {
    inputs: BTreeMap<String, serde::de::IgnoredAny>,
    outputs: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Output {
    imports: Vec<Import>,
    exports: Vec<String>,
    inputs: BTreeMap<String, Contribution>,
}

impl Output {
    fn read_source(&self, stage: &Path, limit: usize) -> Result<String, BuildError> {
        let file = fs::File::open(stage.join(BUNDLE_FILENAME))?;
        let bytes = file.metadata()?.len();
        // esbuild indents each export by two spaces. Only read an oversized
        // file if removing that indentation could bring it within the limit.
        if bytes > (limit + 2 * self.exports.len()) as u64 {
            return Err(self.too_large(bytes, limit));
        }
        let raw = std::io::read_to_string(file)?;
        if raw.len() > limit && admit::formatted_len(&raw)? > limit {
            return Err(self.too_large(raw.len() as u64, limit));
        }
        Ok(raw)
    }

    fn too_large(&self, bytes: u64, limit: usize) -> BuildError {
        let mut inputs: Vec<_> = self
            .inputs
            .iter()
            .filter(|(_, input)| input.bytes_in_output > 0)
            .collect();
        inputs.sort_by_key(|(_, input)| std::cmp::Reverse(input.bytes_in_output));
        let largest = inputs
            .into_iter()
            .take(3)
            .map(|(path, input)| format!("{path} ({} bytes)", input.bytes_in_output))
            .collect::<Vec<_>>();
        let mut message = format!(
            "Native {BUNDLE_FILENAME} is {bytes} bytes and exceeds the Ibex max_source_bytes limit of {limit} bytes. \
             Remove unused imports or choose a smaller package entry point."
        );
        if !largest.is_empty() {
            message.push_str(" Check the largest contributions from ");
            message.push_str(&largest.join(", "));
            message.push('.');
        }
        BuildError::new("contract-ts-bytecode", message)
    }
}

#[derive(Deserialize)]
struct Import {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contribution {
    bytes_in_output: u64,
}

fn checked_metafile(stage: &Path) -> Result<Metafile, BuildError> {
    let meta: Metafile = serde_json::from_slice(&fs::read(stage.join("meta.json"))?)
        .map_err(|e| bundle_error(format!("invalid metafile: {e}")))?;
    for path in meta.inputs.keys() {
        snapshot::input(stage, path)?;
    }
    Ok(meta)
}

/// The exports of `app.ts` that a browser page calls for its files. No other host does, so a
/// native bundle leaves them out unless Contract declares them.
const WEB_EXPORTS: [&str; 3] = ["pickFiles", "saveFile", "shareFiles"];

/// Staged only for a session actor. It defines the globals that live longer than one call.
const ACTOR_GLOBALS: &str = "__exact_actor.mjs";

/// What a bundle with the `WebSocket` of that file says without a grant.
const SOCKET: &str = "to the grants of app.ts to open this WebSocket";

const NATIVE_ENTRY: &str = "__exact_entry.mjs";

/// The virtual capability whose import stays in the bundle for ibex to bind.
pub const HTTP_CAPABILITY: &str = "exact:http";

fn run_bundler(
    tools: &Tools,
    snapshot: &snapshot::Snapshot,
    req: &BuildRequest<'_>,
    entry: &str,
    public_env: &PublicEnv,
    output: &ToolOutput<'_>,
    allow_direct: bool,
) -> Result<(Metafile, Output), BuildError> {
    let stage = snapshot.path();
    let out = output(
        Command::new(&tools.bundler)
            .arg(format!("./{entry}"))
            .args([
                "--bundle",
                "--minify-syntax",
                // Ibex supports public fields. Lowering them creates a helper with
                // a dynamic key that admission must refuse.
                "--supported:class-field=true",
                "--format=esm",
                "--platform=neutral",
                "--main-fields=module,main",
                "--sourcemap=external",
                "--sources-content=false",
                "--metafile=meta.json",
                "--tsconfig-raw={}",
                // Ibex binds virtual imports under the entry grants.
                "--external:exact:http",
                "--external:exact:secrets",
                "--external:exact:app",
                "--external:exact:table",
            ])
            .args(
                snapshot
                    .work
                    .package_condition
                    .get()
                    .map(|c| format!("--conditions={c}")),
            )
            .args(
                snapshot
                    .work
                    .reader
                    .then_some([
                        "--alias:exact:fetch=./__exact_fetch.mjs",
                        "--inject:./__exact_decoder.mjs",
                    ])
                    .into_iter()
                    .flatten(),
            )
            .args(
                stage
                    .join(ACTOR_GLOBALS)
                    .is_file()
                    .then(|| format!("--inject:./{ACTOR_GLOBALS}")),
            )
            .args(define_args(req.mode, public_env))
            .arg(format!("--target={TARGET_ECMASCRIPT_EDITION}"))
            .arg(format!("--outfile={BUNDLE_FILENAME}"))
            .env_remove("NODE_PATH")
            .current_dir(stage),
    )
    .map_err(|error| cannot_start(&tools.bundler, error))?;
    if !out.status.success() {
        return Err(bundle_error(String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut meta = checked_metafile(stage)?;
    let output_names: Vec<_> = meta.outputs.keys().map(String::as_str).collect();
    if output_names != [BUNDLE_FILENAME, MAP] {
        return Err(bundle_error(format!(
            "expected only {BUNDLE_FILENAME} and its source map, got {output_names:?}"
        )));
    }
    let out: Output = serde_json::from_value(meta.outputs.remove(BUNDLE_FILENAME).unwrap())
        .map_err(|e| bundle_error(format!("invalid bundle metadata: {e}")))?;
    if out.imports.iter().any(|import| {
        !matches!(import.path.as_str(), HTTP_CAPABILITY | secrets::IMPORT)
            && !(allow_direct
                && matches!(
                    import.path.as_str(),
                    direct::APP_CAPABILITY | direct::TABLE_CAPABILITY
                ))
    }) {
        let paths: Vec<_> = out
            .imports
            .iter()
            .map(|import| import.path.as_str())
            .collect();
        return Err(bundle_error(format!(
            "forbidden external/dynamic imports: {paths:?}"
        )));
    }
    Ok((meta, out))
}

fn bundle(
    tools: &Tools,
    snapshot: &snapshot::Snapshot,
    req: &BuildRequest<'_>,
    public_env: &PublicEnv,
    grants: GrantedCapabilities,
    checker: Option<ToolDigest>,
    typed: bool,
    output: &ToolOutput<'_>,
    publication: native::Publication,
    allow_direct: bool,
    direct_trailer: exact_js_api::direct::DirectTrailer,
) -> Result<BuiltBundle, BuildError> {
    let stage = snapshot.path();
    let run = |entry| {
        run_bundler(
            tools,
            snapshot,
            req,
            entry,
            public_env,
            output,
            allow_direct,
        )
    };
    let (mut meta, mut out) = run(req.entry_file)?;
    // An entry point retains all its exports, so another one names those that stay.
    let reexport = |names: &[String]| {
        let names: Vec<_> = names
            .iter()
            .map(|name| serde_json::json!(name).to_string())
            .collect();
        let names = names.join(",");
        fs::write(
            stage.join(NATIVE_ENTRY),
            format!("export {{ {names} }} from './app.ts'"),
        )
    };
    let mut entry = req.entry_file;
    let mut kept = out.exports.clone();
    kept.retain(|name| {
        req.entry_file != "app.ts"
            || !WEB_EXPORTS.contains(&name.as_str())
            || req.expected_sources.contains(name)
    });
    if kept.len() < out.exports.len() {
        entry = NATIVE_ENTRY;
        reexport(&kept)?;
        (meta, out) = run(entry)?;
    }
    let mut local = local::enabled(stage);
    // The checker visits imports inside type-only dependencies too. Only
    // keep the native pump if a binding made it into the executable graph.
    if local && !out.inputs.keys().any(|p| local::binding(p)) {
        let app = snapshot::input(stage, req.entry_file)?;
        let source = fs::read_to_string(&app)?;
        let source = source
            .strip_suffix(local::REEXPORT)
            .ok_or_else(|| bundle_error("missing staged native re-export"))?;
        fs::write(app, source)?;
        if entry == NATIVE_ENTRY {
            kept.retain(|name| name != local::PUMP);
            reexport(&kept)?;
        }
        (meta, out) = run(entry)?;
        local = false;
    }
    meta.inputs.remove(NATIVE_ENTRY);
    out.inputs.remove(NATIVE_ENTRY);
    let mut expected: BTreeSet<_> = req.expected_sources.iter().collect();
    let pump = local::PUMP.to_owned();
    if local {
        expected.insert(&pump);
    }
    let actual: BTreeSet<_> = out.exports.iter().collect();
    let mut reasons = Vec::new();
    // The checker reports a missing export at its place.
    let missing: Vec<_> = expected.difference(&actual).filter(|_| typed).collect();
    if !missing.is_empty() {
        let hint = match req.entry_file {
            "app.ts" => {
                "export a matching function from app.ts for each declared Contract resource"
            }
            _ => "export only the declared functions",
        };
        let names = missing.iter().map(|name| name.as_str());
        reasons.push(BuildError::new(
            "contract-ts-exports",
            format!(
                "{} missing required export(s): {} ({hint})",
                req.entry_file,
                names.collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let undeclared: Vec<_> = actual.difference(&expected).map(|n| n.as_str()).collect();
    if !undeclared.is_empty() {
        let hint = match req.entry_file {
            "app.ts" => {
                "remove `export` from internal helpers not declared as a Contract `resource`, or declare matching `resource` calls in app.contract"
            }
            _ => "export only the declared functions",
        };
        let source = fs::read_to_string(snapshot::input(stage, req.entry_file)?)?;
        let places = undeclared
            .iter()
            .map(|name| check::export_position(&source, Some(name)));
        let places: Vec<_> = places.collect();
        let listed = undeclared.iter().zip(&places);
        let listed = listed.map(|(name, (line, _))| format!("{name} ({}:{line})", req.entry_file));
        let mut refusal = BuildError::new(
            "contract-ts-exports",
            format!(
                "{} exports undeclared export(s): {} ({hint})",
                req.entry_file,
                listed.collect::<Vec<_>>().join(", ")
            ),
        );
        refusal.location = Some(Location {
            file: req.app_dir.join(req.entry_file),
            line: places[0].0,
            col: places[0].1,
        });
        reasons.push(refusal);
    }
    let limit = exact_js_ibex_compile::max_bundle_source_bytes();
    let raw = out.read_source(stage, limit)?;
    let map = fs::read_to_string(stage.join(MAP))?;
    let inputs: Vec<_> = meta.inputs.keys().map(String::as_str).collect();
    let admitted = admit::admit_and_format(
        &raw,
        &map,
        &inputs,
        grants,
        &snapshot.work.mounts,
        publication,
    );
    let (bundle_mjs, uses_intl, counts) = match admitted {
        Ok(admitted) if reasons.is_empty() => admitted,
        admitted => {
            reasons.extend(match admitted {
                Ok((bundle, ..)) => bundle.native_error,
                Err(error) => Some(error),
            });
            return Err(BuildError::joined(reasons).expect("a refusal"));
        }
    };
    // Lazy traps can grow the source after the initial check.
    if bundle_mjs.len() > limit {
        return Err(out.too_large(bundle_mjs.len() as u64, limit));
    }
    let exports: Vec<_> = bundle_mjs
        .export()
        .into_iter()
        .flat_map(|clause| clause.bindings.iter().map(|(name, _)| name.clone()))
        .collect();
    if exports.iter().collect::<BTreeSet<_>>() != actual {
        return Err(bundle_error(
            "export clause disagrees with bundler metadata",
        ));
    }
    let modules = out
        .inputs
        .iter()
        .map(|(path, contribution)| ModuleRecord {
            path: path.clone(),
            origin: node_module_pkg(path)
                .map_or_else(|| "app".into(), |pkg| format!("node_modules/{pkg}")),
            bytes_in_output: contribution.bytes_in_output,
        })
        .collect();
    let manifest = BundleManifest {
        format_version: 1,
        ecmascript_edition: TARGET_ECMASCRIPT_EDITION.into(),
        exports,
        export_range: bundle_mjs.export().map(|clause| clause.range.clone()),
        modules,
        uses_intl,
        defined_env: std::iter::once("NODE_ENV")
            .chain(public_env.keys())
            .map(String::from)
            .collect(),
        runtime_keys: bundle_mjs.runtime_keys.clone(),
        bundle_sha256: sha256_hex(bundle_mjs.as_bytes()),
        tools: ToolDigests {
            bundler: tool_digest("esbuild", &tools.bundler, output)?,
            checker,
        },
    };
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| bundle_error(e.to_string()))?;
    let retains = |path: &str| out.imports.iter().any(|i| i.path == path);
    let direct_app = retains(direct::APP_CAPABILITY);
    let direct_table = retains(direct::TABLE_CAPABILITY);
    let direct_trailer = if direct_app || direct_table {
        direct_trailer
    } else {
        Default::default()
    };
    Ok(BuiltBundle {
        grants,
        fetch: retains(HTTP_CAPABILITY).then(Vec::new),
        secrets: retains(secrets::IMPORT).then(Vec::new),
        sockets: bundle_mjs.contains(SOCKET).then(Vec::new),
        direct_app,
        direct_table,
        direct_trailer,
        bundle_mjs,
        manifest,
        manifest_json: format!("{json}\n"),
        counts,
    })
}

fn bundle_error(message: impl Into<String>) -> BuildError {
    BuildError::new("contract-ts-bundle", message)
}

/// `error` without the unresolved imports at a place that the checker names in `checked`.
fn unnamed(mut error: BuildError, checked: &str) -> Option<BuildError> {
    let checked = checked.replace('\\', "/");
    let named = |rest: &[&str]| {
        // A place is `file:line:column:`, whose column counts from zero.
        let place = rest.iter().find(|line| !line.is_empty())?;
        let mut place = place.trim().strip_suffix(':')?.rsplitn(3, ':');
        let column = place.next()?.parse::<u32>().ok()? + 1;
        let (line, file) = (place.next()?, place.next()?);
        Some(checked.contains(&format!("/{file}({line},{column}) TS")))
    };
    let lines: Vec<_> = error.message.lines().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut repeated = false;
    for (at, line) in lines.iter().enumerate() {
        if line.contains(" [ERROR] ") || line.contains(" [WARNING] ") {
            repeated = line.contains(" [ERROR] Could not resolve ")
                && named(&lines[at + 1..]).unwrap_or(false);
        }
        // The last line counts the errors.
        if !repeated && !line.ends_with(" errors") {
            kept.push(line);
        }
    }
    let message = kept.join("\n").trim().to_owned();
    error.message = message;
    (!error.message.is_empty()).then_some(error)
}

fn node_module_pkg(path: &str) -> Option<&str> {
    let rest = path
        .rsplit_once("/node_modules/")
        .map(|(_, rest)| rest)
        .or_else(|| path.strip_prefix("node_modules/"))?;
    let mut parts = rest.split('/');
    let first = parts.next()?;
    if first.starts_with('@') {
        return Some(&rest[..first.len() + 1 + parts.next()?.len()]);
    }
    Some(first)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn tool_digest(
    name: &str,
    binary: &Path,
    output: &ToolOutput<'_>,
) -> Result<ToolDigest, BuildError> {
    let out = output(Command::new(binary).arg("--version"))
        .map_err(|error| cannot_start(binary, error))?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let version = raw.trim().trim_start_matches("Version ");
    if !out.status.success() || version.is_empty() {
        return Err(missing_tools(&format!(
            "cannot identify `{name}` at {}",
            binary.display()
        )));
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(binary)?, &mut hash)?;
    Ok(ToolDigest {
        name: name.into(),
        version: version.into(),
        sha256: format!("{:x}", hash.finalize()),
    })
}

#[cfg(test)]
mod tests;
