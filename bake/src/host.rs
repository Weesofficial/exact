//! The bake of a host crate over a linked Rust data source (LLP 1153.003 D2): what a generated host crate's build
//! script calls in one line, for an app (`scripts/app-shells.mjs`) and a game (`game/app`, `exact-game-app`) alike.
//! It compiles the app's Contract, bakes the first frame through the source, and writes the plan, the compatibility
//! id and the entry (`entry.rs`) the crate includes.
use contract::DataSource;
use std::{collections::BTreeSet, env, fs, path::Path, path::PathBuf};

/// What differs between the two generators' host crates.
pub struct Shape {
    /// Whether the entry takes the manifest's Rust replacement mode (an app). A game's generated hosts require it off.
    pub replacement: bool,
    /// Whether the desktop hosts compose the app's packages and Rust hatches from `packages.rs` and `hatches.rs`,
    /// as a TypeScript app's generated crates do (the crate's `main` is its own), and Android's links the update
    /// store. Otherwise the desktop entry carries `main`, with the packages and no hatches, as a game's does.
    pub composed: bool,
    /// Whether the Apple entry names what it links and takes the update host when the binary has a store, as an
    /// app's does; a game's links every capability into the plain host.
    pub apple_linked: bool,
    /// Whether the bake says a button shortcut on a key the game's `Actions` bind (LLP 1132 D11).
    pub shortcuts: bool,
}

impl Shape {
    /// An app's host crate (LLP 1153.003 D2).
    pub const APP: Shape = Shape {
        replacement: true,
        composed: true,
        apple_linked: true,
        shortcuts: false,
    };
}

/// Take the generated Rust for an APK whose bake runs before Cargo.
/// `files` names extra Rust sources the app's entry includes.
pub fn take_android_linked(files: &[&str]) -> Result<bool, String> {
    let mut sources = vec![
        "baked.rs",
        "hatches.rs",
        "launch.rs",
        "transfers.rs",
        "widgets.rs",
    ];
    sources.extend_from_slice(files);
    crate::take_linked(&sources)
}

/// The entry and its pieces, before `entry.rs` is written: what a game's shared Apple shell compares.
pub struct Entry<'a> {
    /// The platform baked: `apple` resolved to `macos` or `ios`.
    pub platform: &'a str,
    /// The constructor the entry names.
    pub constructor: &'a str,
    /// The compatibility inputs.
    pub inputs: &'a serde_json::Value,
}

#[derive(Default)]
pub(crate) struct ContractSources {
    pub app: BTreeSet<PathBuf>,
    pub watch: BTreeSet<PathBuf>,
}

/// Watch the app's Contract entries for Cargo and keep each entry's source paths.
pub(crate) fn watch_app<T>(
    app: &Path,
    manifest: &contract::Manifest,
    main: Option<&Path>,
    parallel: bool,
    compile_main: impl FnOnce(contract::NativeWatch<'_>) -> T,
) -> Result<(ContractSources, Option<T>), String> {
    let watch = manifest.watch()?.map(|entry| app.join(entry.source));
    let mut sources = ContractSources::default();
    // Widgets and live activities select components from app.contract.
    let entries = [
        (main, &mut sources.app, Some(compile_main)),
        (watch.as_deref(), &mut sources.watch, None),
    ];
    let mut compiled_main = None;
    for (path, sources, compile) in entries {
        let Some(path) = path else { continue };
        let (graph, compiled) =
            contract::watch_native_build(path, parallel && compile.is_some(), |watch| {
                compile.map(|compile| compile(watch))
            });
        sources.extend(
            graph
                .sources
                .into_iter()
                .map(|source| source.path)
                .filter(|path| {
                    path.is_absolute() && path.extension().is_some_and(|e| e == "contract")
                }),
        );
        if let Some(compiled) = compiled {
            debug_assert!(compiled_main.is_none());
            compiled_main = Some(compiled);
        }
    }
    Ok((sources, compiled_main))
}

/// Bake the app at `app_dir` (relative to the crate) for `platform` (`web`, `apple`, `linux`, `android`, `windows`)
/// through `data`, the source the entry constructs as `constructor` (a Rust expression of type `data_type`).
/// `replace` may return an entry that takes the generated one's place (a game's shared Apple shell). `host_work`:
/// whether `data`'s type hands out host work ([`crate::hands_out_work!`], LLP 1047.001 D12). Panics with the
/// bake's error, as a build script reports it.
#[allow(clippy::too_many_arguments)]
pub fn bake<D: DataSource>(
    platform: &str,
    app_dir: &str,
    shape: &Shape,
    data: D,
    host_work: bool,
    data_type: &str,
    constructor: &str,
    replace: impl FnOnce(&Entry) -> Option<String>,
) {
    if platform == "windows" {
        crate::link_windows_resources();
    }
    let platform = if platform == "apple" {
        if matches!(
            env::var("CARGO_CFG_TARGET_OS").as_deref(),
            Ok("ios" | "tvos" | "watchos")
        ) {
            "ios"
        } else {
            "macos"
        }
    } else {
        platform
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // The Android shell is a cdylib only on Android (`exact_painted::canvas_jni!`); off it the library is empty.
    if platform == "android" && env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        fs::write(out.join("entry.rs"), "").unwrap();
        return;
    }
    if platform == "android"
        && take_android_linked(&["entry.rs"]).unwrap_or_else(|e| panic!("Android bake: {e}"))
    {
        return;
    }
    let app = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join(app_dir);
    println!("cargo:rerun-if-env-changed=EXACT_ASSET_ROOTS");
    // The manifest is a game's resolved `.shells/app.json` where it has one (`Manifest::read`).
    for path in [
        "app.json",
        ".shells/app.json",
        "assets",
        "deck",
        "gpu/shaders",
    ]
    .iter()
    .map(|path| app.join(path))
    {
        // A nonexistent watch path makes Cargo rebuild every invocation.
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let source = app.join("app.contract");
    let manifest = contract::Manifest::read(&app).unwrap_or_else(|e| panic!("app.json: {e}"));
    let parallel = cfg!(windows)
        && platform == "windows"
        && env::var_os("CARGO").is_some()
        && env::var("NUM_JOBS").as_deref() != Ok("1");
    let (sources, compiled) = watch_app(&app, &manifest, Some(&source), parallel, |watch| {
        let development = matches!(
            env::var("EXACT_UPDATE_TRUST").as_deref(),
            Ok("development") | Err(env::VarError::NotPresent)
        );
        // Use the map's canonical filename only if it still names the same entry
        // in the same app. A symlinked entry can point into another app.
        let canonical = if development {
            source.canonicalize().ok().filter(|path| {
                path.file_name() == source.file_name()
                    && app.canonicalize().ok().as_deref() == path.parent()
            })
        } else {
            None
        };
        let path = canonical.as_deref().unwrap_or(&source);
        let mapped = canonical.is_some();
        let project_swift = matches!(platform, "ios" | "macos") && {
            println!("cargo:rerun-if-env-changed=EXACT_FORMA_SWIFT");
            env::var("EXACT_FORMA_SWIFT").as_deref() == Ok("1")
        };
        if project_swift {
            contract::forma_gen::compile_path_swift(path, mapped)
        } else {
            watch
                .compile(path, mapped)
                .map(|(plan, map)| (plan, map, None))
        }
    })
    .unwrap_or_else(|e| panic!("app.json: {e}"));
    let (plan, map, swift) = compiled
        .expect("the main entry was supplied")
        .unwrap_or_else(|errors| panic!("app.contract: {}", errors[0]));
    if shape.shortcuts {
        for warning in contract::shortcut_findings(&app.join("app.contract")).unwrap_or_default() {
            println!("cargo:warning={}", warning.to_string().replace('\n', " "));
        }
    }
    // Compatibility reads the source declarations before the bake adds boot answers.
    let mut boot_plan = plan.clone();
    if boot_plan.app_id.is_empty() {
        boot_plan.app_id = manifest.id.clone();
    }
    let grants = data.grants().to_string();
    let baked = contract::bake(boot_plan, data).unwrap_or_else(|e| panic!("bake: {e}"));
    let bytes = baked.encode();
    if let Some(names) = swift {
        let file = out.join("forma.swift");
        if fs::read(&file).ok().as_deref() != Some(names.as_bytes()) {
            fs::write(file, &names).unwrap();
        }
        // Cargo preserves stdout for the selected run even when OUT_DIR has
        // files from earlier runs. Bind the projection to both exact byte sets.
        println!(
            "cargo:metadata=exact-forma-swift={}:{}",
            contract::plan_digest(&bytes),
            contract::plan_digest(names.as_bytes())
        );
    }
    fs::write(out.join("app.plan"), bytes).unwrap();
    let target = env::var("TARGET").unwrap();
    // Android's Canvas host is the Linux host's presenter under Android's own Canvas, so its
    // cohort is Linux's for this target (as apps/caltrain/android/build.rs computes it).
    let cohort = if platform == "android" {
        "linux"
    } else {
        platform
    };
    let compat = crate::compat::compatibility_id_inner(
        &app,
        (cohort, &target),
        &manifest,
        Some(&grants),
        None,
        host_work,
        crate::compat::Sources::compiled(&plan, map.as_ref(), sources),
    )
    .unwrap_or_else(|e| panic!("compatibility id: {e}"));
    drop((plan, map));
    let mode = compat.inputs["rustMode"].as_str().unwrap_or("off");
    assert!(
        shape.replacement || mode == "off",
        "generated game hosts require app.json rust: false"
    );
    fs::write(out.join("compat.json"), compat.to_json()).unwrap();
    // What the APK's build reads beside the plan: its capabilities and derived permissions, and the hatches' install
    // (`hatches.rs`), as a TypeScript app's Android crate writes it.
    if platform == "android" {
        contract::native::android_entry(&app, &manifest, &baked, &out)
            .unwrap_or_else(|e| panic!("android: {e}"));
    }
    let entry = Entry {
        platform,
        constructor,
        inputs: &compat.inputs,
    };
    if let Some(replaced) = replace(&entry) {
        fs::write(out.join("entry.rs"), replaced).unwrap();
        return;
    }
    let mode = match platform {
        // The web links no Rust executor without a module to swap in (LLP 1047 D3).
        "web" => contract::web_rust_mode(&compat.inputs),
        _ => mode,
    };
    let split = contract::native::android_payload() && compat.embedded["trust"] == "production";
    let source = runtime_entry_named(
        data_type,
        constructor,
        mode,
        &compat.inputs,
        split.then_some(ANDROID_MANIFEST_APP),
    )
    .unwrap();
    let linked = if platform == "web" {
        contract::web_linked(&baked, &compat.inputs)
    } else {
        String::new()
    };
    let host = host(
        platform, shape, &app, &baked, &target, &compat, &manifest, &out,
    );
    let embedded = if platform == "android" {
        ""
    } else {
        r#"const PLAN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.plan"));
const COMPAT: &str = include_str!(concat!(env!("OUT_DIR"), "/compat.json"));"#
    };
    let entry_path = out.join("entry.rs");
    let entry = format!("\n{embedded}\n{source}\n{linked}\n{host}\n");
    if fs::read(&entry_path).ok().as_deref() != Some(entry.as_bytes()) {
        fs::write(entry_path, entry).unwrap();
    }
}

/// A `DataSource` value paired with the Rust type path that resolved to it (constructed by [`crate::named!`]), so
/// `app.json`'s `rust.data.type` may name a `pub use` re-export or type alias rather than only the defining path.
pub struct Named<D> {
    path: &'static str,
    data: D,
}

impl<D> Named<D> {
    /// Pair `data` with its compile-time checked type path. Construct through [`crate::named!`].
    #[doc(hidden)]
    pub fn new(path: &'static str, data: D) -> Self {
        Self { path, data }
    }
}

impl<D: exact_runner::host_work::HostWork> exact_runner::host_work::HostWork for Named<D> {
    const LOCAL: bool = D::LOCAL;
}

/// A `DataSource` passed to [`app`]: either a bare source (checked against `std::any::type_name`) or a [`Named`]
/// source from [`crate::named!`] (checked against the compile-time verified authored path).
pub trait SourceSpec {
    /// The underlying `DataSource` type.
    type Data: DataSource;
    /// Unwrap the source and its type path.
    fn into_source(self) -> (Self::Data, &'static str);
}

impl<D: DataSource> SourceSpec for D {
    type Data = D;
    fn into_source(self) -> (D, &'static str) {
        (self, std::any::type_name::<D>())
    }
}

impl<D: DataSource> SourceSpec for Named<D> {
    type Data = D;
    fn into_source(self) -> (D, &'static str) {
        (self.data, self.path)
    }
}

/// Borrowed form of [`SourceSpec`], for mixed bakes (`exact_js_bake::build_mixed_with`, `build_beside`).
pub trait SourceRef {
    /// Borrow the underlying `DataSource` and its type path.
    fn as_source(&self) -> (&dyn DataSource, &'static str);
}

impl<D: DataSource> SourceRef for D {
    fn as_source(&self) -> (&dyn DataSource, &'static str) {
        (self, std::any::type_name::<D>())
    }
}

impl<D: DataSource> SourceRef for Named<D> {
    fn as_source(&self) -> (&dyn DataSource, &'static str) {
        (&self.data, self.path)
    }
}

/// A generated host crate's bake (LLP 1153.003 D2), its build script's one line: the app one level up from
/// `.exact/shells/<kind>` at `app_dir`, baked for `platform` through `data`, the source app.json's `rust.data` names,
/// which the entry holds in host storage, and whether its type hands out host work ([`crate::hands_out_work!`]).
pub fn app<S: SourceSpec>(platform: &str, app_dir: &str, data: S, host_work: bool) {
    let app = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join(app_dir);
    let declared = contract::Manifest::read(&app)
        .and_then(|manifest| manifest.rust_data())
        .unwrap_or_else(|e| panic!("app.json: {e}"))
        .unwrap_or_else(|| panic!("app.json names no rust.data"));
    let (data, passed) = data.into_source();
    assert_eq!(
        passed, declared.ty,
        "the source is the one app.json's rust.data names (wrap a re-exported or aliased type with `exact_bake::named!({}, …)`)",
        declared.ty
    );
    let data_type = format!("exact_data_host::Storage<{}>", declared.ty);
    let constructor = format!("exact_data_host::Storage::new({})", declared.source);
    bake(
        platform,
        app_dir,
        &Shape::APP,
        data,
        host_work,
        &data_type,
        &constructor,
        |_| None,
    );
}

/// The entry's host: its exports over `AppData`, and the desktop hosts' `main` with the packages they compose.
#[allow(clippy::too_many_arguments)]
fn host(
    platform: &str,
    shape: &Shape,
    app: &Path,
    baked: &exact_plan::Plan,
    target: &str,
    compat: &crate::Compat,
    manifest: &contract::Manifest,
    out: &Path,
) -> String {
    let composed = if shape.composed {
        // The packages' Linux or Windows implementations (`exact_packages()`) and the app's Rust hatches
        // (`exact_hatches()`, from modules/<platform>), as a TypeScript app's crates compose them.
        contract::native::write_desktop_packages(platform, app, &baked.encode(), target, out)
            .and_then(|()| contract::native::write_desktop_hatches(platform, app, target, out))
            .unwrap_or_else(|e| panic!("packages: {e}"));
        "exact_painted::Composed { packages: exact_packages(), hatches: exact_hatches() }"
    } else {
        "exact_painted::Composed { packages: exact_packages(), ..Default::default() }"
    };
    let packages = if !matches!(platform, "linux" | "windows") {
        String::new()
    } else if shape.composed {
        r#"include!(concat!(env!("OUT_DIR"), "/packages.rs"));
include!(concat!(env!("OUT_DIR"), "/hatches.rs"));"#
            .to_string()
    } else {
        // The packages' Linux or Windows implementations (LLP 1133.022 D10 item 5).
        contract::native::plan_packages(app, baked, target)
            .unwrap_or_else(|e| panic!("packages: {e}"))
    };
    let main = match platform {
        "linux" => compat.linux_main(composed),
        "windows" => format!(
            "{}fn main() {{ std::process::exit(exact_windows::run_baked::<AppData, ADMIT_AGENT>({:?}, window(), PLAN, COMPAT, {composed}, SERVICES)); }}",
            compat
                .windows_shell(baked, manifest)
                .unwrap_or_else(|e| panic!("app.json: {e}")),
            manifest.name,
        ),
        "web" => "exact_web::host!(AppData, PLAN, COMPAT, app_data);".into(),
        "macos" | "ios" if shape.apple_linked => {
            let host = if compat.inputs["store"]["L"] == "0" {
                "exact_apple"
            } else {
                "exact_apple_update"
            };
            // What the archive links, as its compatibility inputs name it (LLP 1047.001 D2).
            format!(
                "{}{host}::host!(AppData, PLAN, COMPAT; linked = EXACT_LINKED);",
                crate::apple_link(compat, host)
            )
        }
        "macos" | "ios" => apple_host("PLAN", "COMPAT"),
        "android" => android_host(shape.composed && compat.inputs["store"]["L"] != "0"),
        _ => panic!("unsupported host platform: {platform}"),
    };
    format!("{packages}\n{main}")
}

/// The Canvas host's exports over `AppData`, with the hatches `android_entry` wrote, an app's and a game's alike (LLP
/// 1115.001.000 D4, D5); `updates`, the update store's opener, which an app's crate links at deploy.store.android "A"
/// (LLP 1030.006 D3).
fn android_host(updates: bool) -> String {
    let updates = if updates {
        ", updates = exact_painted_update::open"
    } else {
        ""
    };
    format!("include!(concat!(env!(\"OUT_DIR\"), \"/hatches.rs\"));\nexact_painted::canvas_jni!(crate::AppData, hatches = crate::exact_hatches(){updates});")
}

/// The Apple host's exports over `AppData`, with the plan and compat.json named by the Rust expressions `plan` and
/// `compat`, linking every capability into the host without an update store.
pub fn apple_host(plan: &str, compat: &str) -> String {
    format!("exact_apple::host!(AppData, {plan}, {compat}, None, std::ptr::null(), app_data);")
}

/// The entry over `data_type`, constructed as `constructor`; a source of `()` is the empty one, named by the app's id.
pub fn runtime_entry(
    data_type: &str,
    constructor: &str,
    mode: &str,
    inputs: &serde_json::Value,
) -> Result<String, String> {
    runtime_entry_named(data_type, constructor, mode, inputs, None)
}

/// The Rust expression that names a data source from the separate Android image.
pub const ANDROID_MANIFEST_APP: &str =
    r#"::exact_painted::android::baked_app(::exact_painted::android_baked!("exact_compat_json"))"#;

fn runtime_entry_named(
    data_type: &str,
    constructor: &str,
    mode: &str,
    inputs: &serde_json::Value,
    app: Option<&str>,
) -> Result<String, String> {
    let manifest = inputs["app"].as_str().map(|app| format!("{app:?}"));
    let app = app.or(manifest.as_deref());
    if data_type != "()" {
        return contract::rust_entry_naming(data_type, constructor, mode, inputs, app);
    }
    // Native storage asks the source's identity before the runner binds the plan.
    empty_entry(
        constructor,
        inputs,
        app.ok_or("game runtime needs an app id")?,
    )
}

/// The entry over an empty data source, which names the app by `app`, a Rust expression of type `&str`.
pub fn empty_entry(
    constructor: &str,
    inputs: &serde_json::Value,
    app: &str,
) -> Result<String, String> {
    // An empty source has nothing to place: the shared Apple game shell's entry is the same for every placement.
    let entry =
        contract::rust_entry_composed("ExactEmptyData", constructor, "off", inputs, Some(app))?;
    Ok(format!(
        r#"#[derive(Default)]
struct ExactEmptyData;
impl exact_runner::DataSource for ExactEmptyData {{
    fn app_id(&self) -> &str {{ {app} }}
    fn query(&mut self, source: &str, args: &[exact_runner::Value])
        -> Result<exact_runner::Value, exact_runner::DataError>
    {{
        exact_runner::DataSource::query(&mut (), source, args)
    }}
}}
{entry}"#
    ))
}

#[cfg(test)]
mod tests {
    /// A game's Android entry connects the hatches as an app's does (expo/exact#1468).
    #[test]
    fn the_canvas_host_is_handed_the_hatches_with_or_without_an_update_store() {
        for updates in [false, true] {
            let entry = super::android_host(updates);
            assert!(entry.starts_with("include!(concat!(env!(\"OUT_DIR\"), \"/hatches.rs\"));"));
            assert!(
                entry.contains("hatches = crate::exact_hatches()"),
                "{entry}"
            );
            assert_eq!(
                entry.contains("exact_painted_update::open"),
                updates,
                "{entry}"
            );
        }
    }

    #[test]
    fn split_android_sources_take_their_name_from_the_signed_receipt() {
        for source in ["()", "Data"] {
            let entry = |app| {
                let inputs = serde_json::json!({"app": app, "linked": []});
                super::runtime_entry_named(
                    source,
                    "Default::default()",
                    "off",
                    &inputs,
                    Some(super::ANDROID_MANIFEST_APP),
                )
                .unwrap()
            };
            let first = entry("com.example.one");
            assert_eq!(first, entry("com.example.two"));
            assert!(first.contains(&format!(".named({})", super::ANDROID_MANIFEST_APP)));
            if source == "()" {
                assert!(first.contains(&format!(
                    "fn app_id(&self) -> &str {{ {} }}",
                    super::ANDROID_MANIFEST_APP
                )));
            }
        }
    }

    #[test]
    fn named_source_carries_the_authored_path_for_both_owned_and_borrowed_traits() {
        use super::{Named, SourceRef, SourceSpec};

        #[derive(Default)]
        struct LocalSource;
        impl contract::DataSource for LocalSource {
            fn query(
                &mut self,
                source: &str,
                _args: &[exact_runner::Value],
            ) -> Result<exact_runner::Value, exact_runner::DataError> {
                Err(exact_runner::DataError::UnknownSource(source.into()))
            }
        }

        let bare = LocalSource;
        let (_, bare_ref_path) = SourceRef::as_source(&bare);
        let (_, bare_path) = SourceSpec::into_source(bare);
        assert_eq!(bare_ref_path, std::any::type_name::<LocalSource>());
        assert_eq!(bare_path, std::any::type_name::<LocalSource>());

        #[derive(Default)]
        struct WorkSource;
        impl contract::DataSource for WorkSource {
            fn query(
                &mut self,
                source: &str,
                _args: &[exact_runner::Value],
            ) -> Result<exact_runner::Value, exact_runner::DataError> {
                Err(exact_runner::DataError::UnknownSource(source.into()))
            }
        }
        impl exact_runner::host_work::HostWork for WorkSource {
            const LOCAL: bool = true;
        }

        let named = Named::new("koma_data::Koma", LocalSource);
        assert!(!crate::hands_out_work!(named));
        assert_eq!(SourceRef::as_source(&named).1, "koma_data::Koma");
        assert_eq!(SourceSpec::into_source(named).1, "koma_data::Koma");

        let work = Named::new("koma_data::Work", WorkSource);
        assert!(crate::hands_out_work!(work));
        assert!(crate::hands_out_work!(&work));
        const { assert!(<Named<WorkSource> as exact_runner::host_work::HostWork>::LOCAL) };
    }
}
