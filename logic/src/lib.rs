//! Optional Rust data executors: embedded first frame, replacement after first pixel.
//! @ref LLP 1029.000 — independently built data modules, one encoded seam on every host.

/// The placement proxy a Rust-only app's generated entry wraps its source in (`rust.placement`).
#[cfg(not(target_arch = "wasm32"))]
pub use exact_data;
use exact_logic_abi as abi;
#[doc(hidden)]
pub use exact_plan;
use exact_plan::{Plan, Value};
#[doc(hidden)]
pub use exact_runner;
use exact_runner::{Answer, DataError, DataSource, Outcome, Store, Target};
use sha2::{Digest, Sha256};

/// Version of the data-only Rust module protocol this host accepts.
pub const ABI: u32 = abi::ABI;

#[cfg(target_arch = "wasm32")]
mod browser;
mod configured;
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
mod native;
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
mod tiered;
#[cfg(not(target_arch = "wasm32"))]
mod wasm;

/// The running binary's exact Rust target triple.
pub const TARGET: &str = env!("EXACT_LOGIC_TARGET");
/// Maximum admitted compiled artifact, before any engine is created.
pub const MAX_MODULE: usize = 32 << 20;

trait Executor {
    fn call(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String>;
    #[cfg(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    ))]
    fn stateless(&self) -> bool {
        false
    }
}
type Loader = fn(&[u8]) -> Result<Box<dyn Executor>, String>;
type Preloader = fn(&[u8]) -> Result<bool, String>;

/// A host links one concrete constructor; unused executors can be dead-stripped.
/// Replacement constructs a fresh session, retaining the admitted identity/grants.
/// Receipts pair bytes; they do not authenticate their author. The host must obtain
/// replacements through its admitted development origin or signed update channel.
pub struct Swappable<D> {
    embedded: Option<D>,
    app_id: String,
    /// Under a variant, the base app's id (LLP 1030.008 D2): a module's own
    /// crate names it, and it is admitted where `app_id` is.
    base: Option<String>,
    grants: String,
    preloads: Vec<exact_runner::request::Preload>,
    launch: Option<exact_runner::request::Launch>,
    mode: &'static str,
    loader: Option<Loader>,
    preloader: Option<Preloader>,
    bytes: Option<Vec<u8>>,
    revision: Option<String>,
    plan: Option<Vec<u8>>,
    executor: Option<Box<dyn Executor>>,
    /// The embedded crate's Canvas 2D roster (LLP 1056 D1), kept across a
    /// replacement: the roster is part of the binary.
    canvas_surfaces: Vec<(String, usize)>,
    /// The source the binary compiled natively, and how to make that source
    /// again: a Rust candidate built from the same source runs it instead.
    native: Option<Native<D>>,
}

/// The source digest a binary compiled its data crate from, and its constructor.
type Native<D> = (&'static str, fn() -> D);

impl<D: DataSource> Swappable<D> {
    fn configured(embedded: D, mode: &'static str, loader: Option<Loader>) -> Self {
        Self {
            app_id: embedded.app_id().into(),
            base: None,
            grants: embedded.grants().into(),
            preloads: embedded.preloads().to_vec(),
            launch: embedded.launch(),
            canvas_surfaces: embedded.canvas_surfaces(),
            embedded: Some(embedded),
            mode,
            loader,
            preloader: None,
            bytes: None,
            revision: None,
            plan: None,
            executor: None,
            native: None,
        }
    }
    /// The app's identity from its manifest (`app.json`'s `app.id`), for an
    /// embedded source that names none (`DataSource::app_id`'s default). The
    /// hosts key the app's storage roots, kept answers and persisted states by
    /// this id; without one a native host gives the app no storage, and an
    /// agent drive's named store (`--storage`) would be memory. A source that
    /// names its own id keeps it: its users' files are already under it.
    pub fn named(mut self, app: &str) -> Self {
        if self.app_id.is_empty() {
            self.app_id = app.into();
        }
        self
    }
    /// [`Self::named`] for a variant (LLP 1030.008 D2): `app` is the
    /// variant's identity and `base` the app's, which a source naming its own
    /// id names. Both take the variant's, so its storage is its own.
    pub fn named_variant(mut self, app: &str, base: &str) -> Self {
        if self.app_id.is_empty() || self.app_id == base {
            self.app_id = app.into();
        }
        self.base = Some(base.into());
        self
    }
    /// A replacement's source keeps the identity this one was admitted under.
    fn admitted(mut self, app: &str, base: &Option<String>) -> Self {
        self.app_id = app.into();
        self.base = base.clone();
        self
    }
    /// Whether `id`, as a module or candidate names itself, is this app.
    fn names_this_app(&self, id: &str) -> bool {
        id == self.app_id || self.base.as_deref() == Some(id)
    }
    /// Attach the binary's checked process-start requests (LLP 1162.000 D2).
    pub fn with_preloads(mut self, preloads: &'static [exact_runner::request::Preload]) -> Self {
        self.preloads = preloads.to_vec();
        self
    }

    /// Name the source digest (`scripts/rust.mjs` `nativeSource`) the binary
    /// compiled `make`'s data crate from. A Rust candidate whose receipt names
    /// the same source is that code already: replacement makes it natively,
    /// so a module costs interpretation only while it differs from the binary.
    /// The comparison is of source, never of the wasm module, whose bytes can
    /// stay the same while a native-only arm changed (LLP 1030 D3a).
    pub fn with_native(mut self, source: &'static str, make: fn() -> D) -> Self {
        self.native = Some((source, make));
        self
    }
    /// Runtime policy selection. Generated entries should prefer concrete constructors.
    pub fn new(embedded: D, policy: &str) -> Self {
        match policy {
            "wasm" => Self::wasm(embedded),
            "native" => Self::native(embedded),
            "tiered" => Self::tiered(embedded),
            "browser" => Self::browser(embedded),
            _ => Self::off(embedded),
        }
    }
    /// Keep embedded data and refuse Rust replacement; links no interpreter.
    pub fn off(embedded: D) -> Self {
        Self::configured(embedded, "off", None)
    }
    /// Interpret portable wasm, never generating executable memory.
    pub fn wasm(embedded: D) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::configured(embedded, "wasm", Some(wasm::load))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self::browser(embedded)
        }
    }
    /// Load a data-only shared library on macOS, Linux, Windows or Android.
    pub fn native(embedded: D) -> Self {
        #[cfg(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        ))]
        {
            let mut source = Self::configured(embedded, "native", Some(native::load));
            source.preloader = Some(native::preload);
            source
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        )))]
        {
            Self::configured(embedded, "native", None)
        }
    }
    /// Run portable, explicitly stateless logic while its native image loads.
    /// Promotion changes only the executor, without restarting the host session.
    pub fn tiered(embedded: D) -> Self {
        #[cfg(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        ))]
        {
            Self::configured(embedded, "tiered", Some(tiered::load))
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        )))]
        {
            Self::configured(embedded, "tiered", None)
        }
    }
    /// Execute wasm in the browser's existing WebAssembly executor.
    pub fn browser(embedded: D) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            Self::configured(embedded, "wasm", Some(browser::load))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::configured(embedded, "wasm", None)
        }
    }
    fn call(
        &mut self,
        target: Option<Target>,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Option<&Outcome>,
    ) -> Result<Answer, DataError> {
        let request = abi::call_request(target, store, source, args, outcome)
            .map_err(DataError::Interface)?;
        let bytes = self.run(&request)?;
        abi::call_reply(&bytes, store)
    }
    /// Run one request on the active executor. A call that fails may have
    /// run, and changed the module's own state, before it failed: a trap
    /// leaves the instance's memory undefined, and a reply over the seam's
    /// bound is refused after its answer ran. So the instance is discarded
    /// and the module activated afresh, and the failure costs that call only
    /// (LLP 1029.000 §3: module-local caches may be discarded).
    fn run(&mut self, request: &[u8]) -> Result<Vec<u8>, DataError> {
        let engine = self.executor.as_mut().ok_or_else(|| {
            DataError::Unavailable("Rust module awaits post-pixel activation".into())
        })?;
        let error = match engine.call(request) {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        self.executor = None;
        if let Err(again) = self.activate_module() {
            return Err(DataError::Interface(format!(
                "{error}; activating the module again failed: {again}"
            )));
        }
        Err(DataError::Interface(error))
    }
    fn activate_module(&mut self) -> Result<(), String> {
        if self.executor.is_some() {
            return Ok(());
        }
        let bytes = self.bytes.as_ref().ok_or("Rust candidate has no bytes")?;
        if let Some(preload) = self.preloader {
            if !preload(bytes)? {
                return Err("Rust native image preparation is pending".into());
            }
        }
        let mut engine = self
            .loader
            .ok_or("Rust executor is disabled for this client")?(bytes)?;
        let (app, grants) = abi::metadata_reply(&engine.call(&abi::metadata_request())?)?;
        if !self.names_this_app(&app) || grants.trim() != self.grants.trim() {
            return Err("loaded Rust module changes admitted app identity or grants".into());
        }
        if let Some(plan) = &self.plan {
            abi::unit_reply(&engine.call(&abi::bind_request(plan)?)?)?;
        }
        abi::unit_reply(&engine.call(&abi::activate_request())?)?;
        self.executor = Some(engine);
        Ok(())
    }
}

impl<D: DataSource> exact_runner::DataSourceWrapper for Swappable<D> {
    fn queued_send_replacer(
        &mut self,
        source: Option<&str>,
    ) -> Option<exact_runner::QueuedSendReplacer> {
        self.embedded.as_mut()?.queued_send_replacer(source)
    }

    fn prepare_snapshot(
        &mut self,
        module: Option<exact_runner::SnapshotModule<'_>>,
        deadline: std::time::Instant,
    ) -> Result<(), DataError> {
        self.embedded
            .as_mut()
            .ok_or_else(|| DataError::Unavailable("snapshot needs the embedded cohort".into()))?
            .prepare_snapshot(module, deadline)
    }

    fn take_storage_changed(&mut self) -> bool {
        self.embedded
            .as_mut()
            .is_some_and(DataSource::take_storage_changed)
    }

    fn note_storage_changed(&mut self) {
        if let Some(embedded) = &mut self.embedded {
            embedded.note_storage_changed();
        }
    }

    fn set_document_owner(&mut self, owner: u64) {
        if let Some(embedded) = &mut self.embedded {
            embedded.set_document_owner(owner);
        }
    }

    fn render_web(&mut self) {
        if let Some(embedded) = &mut self.embedded {
            embedded.render_web();
        }
    }

    fn preload(&self) -> Result<bool, DataError> {
        if let Some(embedded) = &self.embedded {
            return embedded.preload();
        }
        match (self.preloader, self.bytes.as_deref()) {
            (Some(preload), Some(bytes)) => preload(bytes).map_err(DataError::Unavailable),
            _ => Ok(true),
        }
    }
    fn ambient_taint(&self, source: &str) -> (bool, bool) {
        self.embedded
            .as_ref()
            .map_or((false, false), |embedded| embedded.ambient_taint(source))
    }
    fn when_preloaded(&self, wake: Box<dyn FnOnce() + Send>) {
        if let Some(embedded) = &self.embedded {
            return embedded.when_preloaded(wake);
        }
        match (self.preloader, self.bytes.as_deref()) {
            #[cfg(any(
                target_os = "macos",
                target_os = "linux",
                target_os = "windows",
                target_os = "android"
            ))]
            (Some(_), Some(bytes)) => native::when_loaded(bytes, wake),
            _ => wake(),
        }
    }
    fn app_id(&self) -> &str {
        &self.app_id
    }
    fn launch(&self) -> Option<exact_runner::request::Launch> {
        self.launch.clone()
    }
    fn preloads(&self) -> &[exact_runner::request::Preload] {
        &self.preloads
    }

    fn grants(&self) -> &str {
        &self.grants
    }
    fn revision(&self) -> Option<&str> {
        self.revision
            .as_deref()
            .or_else(|| self.embedded.as_ref().and_then(DataSource::revision))
    }
    fn ready(&self) -> bool {
        self.embedded
            .as_ref()
            .map(DataSource::ready)
            .unwrap_or(self.executor.is_some())
    }
    fn configure_storage(
        &mut self,
        data: std::path::PathBuf,
        cache: std::path::PathBuf,
        temporary: std::path::PathBuf,
    ) -> Result<(), DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.configure_storage(data, cache, temporary)?;
        }
        Ok(())
    }
    fn configure_secrets(
        &mut self,
        secrets: std::sync::Arc<dyn exact_runner::SharedSecrets>,
    ) -> Result<(), DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.configure_secrets(secrets)?;
        }
        Ok(())
    }
    fn continuation(&mut self, token: u64) -> Option<Box<dyn FnOnce() -> Outcome + Send>> {
        self.embedded.as_mut()?.continuation(token)
    }
    fn host_continuation(&self, token: u64) -> bool {
        self.embedded
            .as_ref()
            .is_some_and(|embedded| embedded.host_continuation(token))
    }
    fn placement(&self) -> exact_runner::Placement {
        self.embedded
            .as_ref()
            .map(DataSource::placement)
            .unwrap_or_default()
    }
    /// A replaced Rust module's calls run to completion.
    fn interrupt(&self) -> Option<exact_runner::Interrupt> {
        self.embedded.as_ref().and_then(DataSource::interrupt)
    }
    fn native(&self) -> Option<exact_runner::Native> {
        self.embedded.as_ref().and_then(DataSource::native)
    }
    /// The embedded source's overlay, or the loaded module's through the
    /// ABI's overlay operation, called synchronously as an answer is.
    fn overlay(
        &mut self,
        source: &str,
        args: &[Value],
        answer: &Value,
        writes: &[exact_runner::Write<'_>],
    ) -> Result<Option<exact_runner::Overlaid>, DataError> {
        if let Some(embedded) = &mut self.embedded {
            return embedded.overlay(source, args, answer, writes);
        }
        // Before activation the module can't overlay: the answer shows.
        if self.executor.is_none() {
            return Ok(None);
        }
        let request =
            abi::overlay_request(source, args, answer, writes).map_err(DataError::Interface)?;
        let bytes = self.run(&request)?;
        abi::overlay_reply(&bytes)
    }
    fn forgotten(&mut self, store: &exact_runner::Store, in_flight: &[exact_runner::InFlight<'_>]) {
        if let Some(embedded) = &mut self.embedded {
            embedded.forgotten(store, in_flight);
        }
    }
    fn dispatch(&mut self, token: u64, store: &Store) -> exact_runner::Dispatch {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.dispatch(token, store),
            None => exact_runner::Dispatch::Missing,
        }
    }
    fn release(&mut self, store: &Store) -> Vec<(u64, exact_runner::Dispatch)> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.release(store),
            None => Vec::new(),
        }
    }
    fn discard(&mut self, token: u64) {
        if let Some(embedded) = self.embedded.as_mut() {
            embedded.discard(token);
        }
    }
    fn background(&mut self, store: &Store) -> Option<exact_runner::Request> {
        self.embedded.as_mut()?.background(store)
    }
    fn background_landed(
        &mut self,
        store: &Store,
        outcome: Outcome,
    ) -> Result<Option<exact_runner::Request>, DataError> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.background_landed(store, outcome),
            None => Ok(None),
        }
    }
    fn background_state(&self) -> Option<exact_runner::BackgroundState> {
        self.embedded.as_ref()?.background_state()
    }
    fn keep_sent(
        &mut self,
        store: &Store,
        let_go: &[exact_runner::InFlight<'_>],
        refused: bool,
    ) -> Vec<Option<u64>> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.keep_sent(store, let_go, refused),
            None => vec![None; let_go.len()],
        }
    }
    fn keeps_sent(&self, fetch: u64) -> bool {
        self.embedded
            .as_ref()
            .is_some_and(|embedded| embedded.keeps_sent(fetch))
    }
    fn timer_before_reply(
        &mut self,
        store: &Store,
        in_flight: exact_runner::InFlight<'_>,
        fetch: Option<u64>,
    ) -> Option<(u64, exact_runner::Request)> {
        self.embedded
            .as_mut()?
            .timer_before_reply(store, in_flight, fetch)
    }
    fn module_landed(
        &mut self,
        store: &mut Store,
        token: u64,
        outcome: Outcome,
    ) -> Result<(), DataError> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.module_landed(store, token, outcome),
            None => Ok(()),
        }
    }
    fn take_reports(&mut self) -> Vec<exact_runner::Report> {
        self.embedded
            .as_mut()
            .map_or_else(Vec::new, |embedded| embedded.take_reports())
    }
    fn module_delivery(
        &mut self,
        store: &mut Store,
        token: u64,
        outcome: Outcome,
    ) -> Result<Option<exact_runner::Request>, DataError> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.module_delivery(store, token, outcome),
            None => Ok(None),
        }
    }
    fn take_logs(&mut self) -> Vec<String> {
        self.embedded
            .as_mut()
            .map(DataSource::take_logs)
            .unwrap_or_default()
    }
    fn parse_tool(
        &mut self,
        fetch: Option<u64>,
        continuation: Option<u64>,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if let Some(source_impl) = &mut self.embedded {
            source_impl.parse_tool(fetch, continuation, store, source, args, outcome)
        } else {
            self.call(None, store, source, args, Some(&outcome))
        }
    }

    fn module_identity(&self, source: &str) -> Option<exact_runner::ModuleIdentity> {
        self.embedded
            .as_ref()
            .and_then(|m| m.module_identity(source))
    }

    fn take_aborted(&mut self) -> Vec<u64> {
        self.embedded
            .as_mut()
            .map(DataSource::take_aborted)
            .unwrap_or_default()
    }
    fn abort_wake(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        if let Some(embedded) = &mut self.embedded {
            embedded.abort_wake(wake);
        }
    }
    fn bind(&mut self, plan: &Plan) {
        if let Some(embedded) = &mut self.embedded {
            embedded.bind(plan);
        } else {
            self.plan = Some(plan.for_data_bind().encode());
        }
    }
    /// A replaced module is not told: its values cross as copies.
    fn adopt(&mut self, source: &str, args: &[Value], value: &Value) {
        if let Some(embedded) = &mut self.embedded {
            embedded.adopt(source, args, value);
        }
    }
    fn activate(&mut self) -> Result<(), DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.activate()
        } else {
            self.activate_module().map_err(DataError::Unavailable)
        }
    }
    fn activate_for_validation(&mut self) -> Result<(), DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.activate_for_validation()
        } else {
            self.activate_module().map_err(DataError::Unavailable)
        }
    }
    fn replacement(&self, plan: &[u8], receipt: &str, module: Vec<u8>) -> Result<Self, DataError> {
        let build = || -> Result<Self, String> {
            if receipt.len() > 1 << 20 || plan.len() > 32 << 20 || module.len() > MAX_MODULE {
                return Err("Rust candidate exceeds artifact size limit".into());
            }
            let meta: serde_json::Value =
                serde_json::from_str(receipt).map_err(|e| e.to_string())?;
            if meta["kind"].as_str() != Some("rust") {
                let embedded = self
                    .embedded
                    .as_ref()
                    .ok_or("active Rust module cannot accept another language")?;
                let embedded = embedded
                    .replacement(plan, receipt, module)
                    .map_err(|e| format!("{e:?}"))?;
                let mut source = Self::configured(embedded, self.mode, self.loader)
                    .admitted(&self.app_id, &self.base);
                source.preloader = self.preloader;
                source.native = self.native;
                return Ok(source);
            }
            if self.loader.is_none() {
                return Err("Rust live updates are disabled for this client; rebuild it".into());
            }
            if meta["version"].as_u64() != Some(1) || meta["abi"].as_u64() != Some(abi::ABI.into())
            {
                return Err("unsupported Rust receipt or seam ABI".into());
            }
            if self.app_id.is_empty()
                || !meta["appId"]
                    .as_str()
                    .is_some_and(|id| self.names_this_app(id))
            {
                return Err("Rust candidate names another app".into());
            }
            if meta["grants"].as_str().map(str::trim) != Some(self.grants.trim()) {
                return Err("Rust candidate changes admitted grants; rebuild the client".into());
            }
            let target = if self.mode == "wasm" {
                "wasm32-unknown-unknown"
            } else {
                TARGET
            };
            if meta["executor"].as_str() != Some(self.mode)
                || meta["target"].as_str() != Some(target)
            {
                return Err("Rust candidate executor or target differs from the client".into());
            }
            let filename = if self.mode == "tiered" {
                "app.module.bin"
            } else if self.mode == "wasm" {
                "app.module.wasm"
            } else if cfg!(target_os = "macos") {
                "app.module.dylib"
            } else if cfg!(target_os = "windows") {
                "app.module.dll"
            } else {
                "app.module.so"
            };
            for (key, name, bytes) in [
                ("plan", "app.plan", plan),
                ("module", filename, module.as_slice()),
            ] {
                let card = &meta[key];
                let digest = format!("{:x}", Sha256::digest(bytes));
                if card["file"].as_str() != Some(name)
                    || card["bytes"].as_u64() != Some(bytes.len() as u64)
                    || card["sha256"].as_str() != Some(&digest)
                {
                    return Err(format!("Rust candidate {key} does not match receipt"));
                }
            }
            let decoded = Plan::decode(plan).map_err(|e| format!("candidate plan: {e:?}"))?;
            if decoded.app_id != self.app_id {
                return Err("Rust candidate plan names another app".into());
            }
            if let Some((source, make)) = self.native {
                if meta["source"].as_str() == Some(source) {
                    let mut native = Self::configured(make(), self.mode, self.loader)
                        .admitted(&self.app_id, &self.base);
                    native.preloads = self.preloads.clone();
                    native.preloader = self.preloader;
                    native.native = self.native;
                    return Ok(native);
                }
            }
            if self.mode == "wasm" && !module.starts_with(b"\0asm\x01\0\0\0") {
                return Err("candidate is not a version 1 wasm module".into());
            }
            Ok(Self {
                embedded: None,
                app_id: self.app_id.clone(),
                base: self.base.clone(),
                grants: self.grants.clone(),
                preloads: self.preloads.clone(),
                launch: self.launch.clone(),
                mode: self.mode,
                loader: self.loader,
                preloader: self.preloader,
                revision: Some(format!("rust:{}:{:x}", self.mode, Sha256::digest(&module))),
                bytes: Some(module),
                plan: Some(decoded.for_data_bind().encode()),
                executor: None,
                canvas_surfaces: self.canvas_surfaces.clone(),
                native: self.native,
            })
        };
        build().map_err(DataError::Unavailable)
    }
    fn canvas_surfaces(&self) -> Vec<(String, usize)> {
        self.canvas_surfaces.clone()
    }
    /// A replaced Rust module does not draw yet: its canvases report the
    /// error through `state` (LLP 1056 stage 1; QUEUE).
    fn draw_2d(
        &mut self,
        surface: &str,
        args: &[Value],
        ctx: &exact_runner::exact_canvas::Context2d,
        frame: &exact_runner::exact_canvas::Frame,
    ) -> Result<bool, exact_runner::exact_canvas::DrawError> {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.draw_2d(surface, args, ctx, frame),
            None => Err("a replaced Rust module does not draw Canvas 2D yet".into()),
        }
    }

    fn draw(
        &mut self,
        request: &exact_runner::DrawRequest<'_>,
        ctx: &exact_runner::exact_canvas::Context2d,
    ) -> exact_runner::Drawn {
        match self.embedded.as_mut() {
            Some(embedded) => embedded.draw(request, ctx),
            None => exact_runner::Drawn::Now(exact_runner::DrawReply {
                error: Some("a replaced Rust module does not draw Canvas 2D yet".into()),
                ..Default::default()
            }),
        }
    }
    fn canvases_retired(&mut self, retired: &[(u64, u32)]) {
        if let Some(embedded) = self.embedded.as_mut() {
            embedded.canvases_retired(retired);
        }
    }
    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        if let Some(embedded) = &mut self.embedded {
            return embedded.query(source, args);
        }
        let mut store = Store::new(&self.grants, []);
        match self.call(None, &mut store, source, args, None)? {
            Answer::Now(v) => Ok(v),
            Answer::Later(_) => Err(DataError::Unavailable(
                "Rust query needs a host request executor".into(),
            )),
        }
    }
    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.answer(store, source, args)
        } else {
            self.call(None, store, source, args, None)
        }
    }
    fn parse(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.parse(store, source, args, outcome)
        } else {
            self.call(None, store, source, args, Some(&outcome))
        }
    }
    fn answer_for(
        &mut self,
        target: Target,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.answer_for(target, store, source, args)
        } else {
            self.call(Some(target), store, source, args, None)
        }
    }
    fn more_for(&mut self, target: Target) -> Vec<exact_runner::Request> {
        self.embedded
            .as_mut()
            .map(|d| d.more_for(target))
            .unwrap_or_default()
    }
    fn parse_fetch_for(
        &mut self,
        target: Target,
        fetch: Option<u64>,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Option<Answer>, DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.parse_fetch_for(target, fetch, store, source, args, outcome)
        } else {
            self.call(Some(target), store, source, args, Some(&outcome))
                .map(Some)
        }
    }
    fn parse_for(
        &mut self,
        target: Target,
        store: &mut Store,
        source: &str,
        args: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        if let Some(embedded) = &mut self.embedded {
            embedded.parse_for(target, store, source, args, outcome)
        } else {
            self.call(Some(target), store, source, args, Some(&outcome))
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod target_tests;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod native_tests;

/// A test's directory, removed when dropped, so a test that fails or panics
/// leaves nothing in the system temp directory.
#[cfg(test)]
pub(crate) struct TempDir(pub(crate) std::path::PathBuf);

#[cfg(test)]
impl std::ops::Deref for TempDir {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl AsRef<std::path::Path> for TempDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
