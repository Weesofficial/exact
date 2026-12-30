//! Runtime-only precompiled `.ibc` app carrier shared by core, Apple, and Android sessions
//! (`LLP 1208` S1, P9, P12).
//!
//! Every [`IbexAppCarrier`] instance owns its decoded [`Plan`], verified `.ibc` bytecode,
//! declared source signatures, and [`IbexEngine`] with zero process-wide mutable state and
//! zero compile-time/Oxc dependencies.

use crate::{verify_ibc_bytes, CachedEntry, IbexEngine, JsHttpTransport};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Kind, Reply};
use exact_js_api::{BytecodeFormat, CallSignature, CompiledModule, EngineConfig, RuntimeFault};
use exact_js_value::{PlanShapes, Shape};
use exact_plan::{Plan, TypesId, Value};
use exact_service_authority::CapSecSession;
use exact_service_http::download::NO_REPLY_FILES;
use exact_service_http::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

pub mod arrays;
pub(crate) mod local;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use local::HostlessCarrier;
pub use local::{LocalCall, LocalRequest, CLOSE, NEXT};

struct SourceSpec {
    params: Vec<TypesId>,
    signature: CallSignature,
}

// Keep the resolver out of hosts that only run local operations.
pub(crate) struct InstallHttp {
    pub(crate) session: CapSecSession,
    /// What the transport does with `exactBodyTo`.
    pub(crate) replies: Result<crate::download::Read, &'static str>,
    stateless: Box<dyn Fn(&mut IbexEngine)>,
    /// Whether the module may send `exact:http` requests. A module that only keeps secrets
    /// installs its services too, and sends nothing.
    pub(crate) fetches: bool,
    /// The store and the `secret.keep` lines that reach it.
    keeps: Option<(crate::capsec_secrets::Bind, Vec<String>)>,
}

impl InstallHttp {
    /// `exact:secrets` for one instance of a session actor. Its timers and sockets change the
    /// store too, so no `send` gates a write (LLP 1172.009.000 D3).
    pub(crate) fn actor_secrets(
        &self,
    ) -> Option<(
        crate::capsec_secrets::Mint,
        std::sync::Arc<dyn crate::capsec_secrets::Watch>,
    )> {
        let (bind, lines) = self.keeps.as_ref()?;
        let writes = std::sync::Arc::new(true.into());
        Some(bind(&self.session, lines, writes))
    }
}

/// The host services the app's capabilities reach.
#[cfg(feature = "direct")]
enum DirectBinding {
    Libraries(Vec<exact_library_carrier::Library>),
    Stub,
}

#[derive(Default)]
struct Services {
    http: Option<std::sync::Arc<dyn JsHttpTransport>>,
    secrets: Option<crate::capsec_secrets::Bind>,
    #[cfg(feature = "direct")]
    direct: Option<DirectBinding>,
}

/// By import and operation: the package the plan links, the options and the reply.
type LocalAllowedMap = BTreeMap<String, (String, Option<Shape>, Shape)>;

/// Session-owned precompiled `.ibc` carrier answering typed [`Plan`] app calls.
pub struct IbexAppCarrier {
    plan: Plan,
    pub(crate) bytecode: Rc<CompiledModule>,
    sources: BTreeMap<String, SourceSpec>,
    engine: IbexEngine,
    /// What local calls keep of the module between them: its realm template, or the decision
    /// to evaluate it for each call. `engine` keeps its own, because a local call's realm has
    /// the turn host's capability slot and a synchronous call's has none.
    local_cache: Cell<Option<CachedEntry>>,
    local_allowed: OnceCell<Rc<LocalAllowedMap>>,
    local_shell: OnceCell<Rc<RefCell<Option<ibex_vm::Vm>>>>,
    retire_replacements: usize,
    pub(crate) install_http: Option<Box<InstallHttp>>,
    services: Services,
    arrays: bool,
    /// See [`IbexAppCarrier::with_local_streams`].
    streams: bool,
}

/// A resource can call the same source as a mutation. Match both operands of each
/// `send` to distinguish them (LLP 1209.001 D1).
fn sent_operations(plan: &Plan) -> Vec<(Option<String>, String)> {
    let mut sends: Vec<(Option<String>, String)> = plan
        .actions
        .iter()
        .flat_map(|row| {
            exact_plan::bytecode::instructions_of(plan.code_at(row.body))
                .map_while(Result::ok)
                .filter(|ins| ins.op == exact_plan::Opcode::Send)
                .filter_map(|ins| {
                    let mutation = plan.mutations.get(ins.args[0] as usize)?;
                    let source = plan.str(exact_plan::StrId(ins.args[1] as u32));
                    Some((Some(plan.str(mutation.name).to_owned()), source.to_owned()))
                })
        })
        .collect();
    sends.sort();
    sends.dedup();
    sends
}

/// Loading a module sends no request, so a check of one needs no network.
struct Unsent;

impl HttpTransport for Unsent {
    fn resolve_ips(&self, _: &str) -> Result<Vec<std::net::IpAddr>, String> {
        Err("a check sends nothing".into())
    }

    fn send_hop(
        &self,
        _: &HttpRequest,
        _: std::net::IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        Err(CarrierError::Transport("a check sends nothing".into()))
    }
}

impl JsHttpTransport for Unsent {}

struct Unkept;

impl crate::capsec_secrets::SecretStore for Unkept {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Err("a check reads no secret".into())
    }

    fn write(&self, _: &str, _: Option<Option<&str>>, _: Option<&str>) -> Result<bool, String> {
        Err("a check keeps no secret".into())
    }
}

// A durable replay can have the same mutation and source as a one-shot send.
fn one_shot(target: Option<(&str, Kind)>) -> Option<&str> {
    match target {
        Some((name, Kind::OneShot)) => Some(name),
        _ => None,
    }
}

/// Send a reply of the wrong shape on as a value its declared type refuses. The engine then
/// spends the ticket and prints the value, which says what was wrong.
fn refused_reply(declared: Option<&Shape>, why: String) -> Vec<u8> {
    let why = Value::from(why);
    // Only a declared string accepts a bare string, and none accepts a present option.
    match declared {
        Some(Shape::String) => Value::some(why).to_bytes(),
        _ => why.to_bytes(),
    }
}

impl IbexAppCarrier {
    /// Open a carrier from encoded `plan_bytes` and precompiled `ibc_bytes`.
    pub fn from_bytes(
        plan_bytes: &[u8],
        ibc_bytes: Vec<u8>,
        config: EngineConfig,
    ) -> Result<Self, String> {
        let plan = Plan::decode(plan_bytes).map_err(|e| format!("decode app plan: {e}"))?;
        Self::from_plan(plan, ibc_bytes, config)
    }

    /// Open a carrier from a decoded [`Plan`] and precompiled `ibc_bytes`.
    pub fn from_plan(plan: Plan, ibc_bytes: Vec<u8>, config: EngineConfig) -> Result<Self, String> {
        crate::check_profile(&ibc_bytes, Some(&config)).map_err(|e| e.to_string())?;
        verify_ibc_bytes(&ibc_bytes).map_err(|e| e.to_string())?;
        let mut sources = BTreeMap::new();
        let mut shapes = PlanShapes::new(&plan);
        for row in &plan.sources {
            let name = plan.str(row.name);
            if exact_plan::host_owned_source(name)
                || plan.module_named(name).is_some()
                || plan.fetch_named(name).is_some()
            {
                continue;
            }
            let start = row.params.start as usize;
            let end = start + row.params.len as usize;
            let params: Vec<_> = plan
                .source_params
                .get(start..end)
                .ok_or("app.ts source parameters run past the plan table. Rebuild the app.")?
                .iter()
                .map(|param| param.ty)
                .collect();
            let args = params
                .iter()
                .map(|&ty| shapes.shape(ty))
                .collect::<Result<Vec<_>, _>>()?;
            let result = Some(shapes.shape(row.ty)?);
            sources.insert(
                name.to_owned(),
                SourceSpec {
                    params,
                    signature: CallSignature { args, result },
                },
            );
        }
        let engine = IbexEngine::new(config).map_err(|e| e.to_string())?;
        let bytecode = CompiledModule {
            name: "app.ibc".into(),
            format: BytecodeFormat::Ibex,
            bytes: ibc_bytes,
        };
        Ok(Self {
            plan,
            bytecode: Rc::new(bytecode),
            sources,
            engine,
            local_cache: Cell::new(None),
            local_allowed: OnceCell::new(),
            local_shell: OnceCell::new(),
            retire_replacements: 0,
            install_http: None,
            services: Services::default(),
            arrays: false,
            streams: false,
        })
    }

    /// Bytes of a local call cross beside its plan value, in the encoding of [`arrays`]. The
    /// host's module providers must read it and answer in it.
    pub fn with_local_arrays(self) -> Self {
        Self {
            arrays: true,
            ..self
        }
    }

    /// A call can read the streams of the app's modules. The host answers the requests that
    /// [`LocalRequest`] describes.
    pub fn with_local_streams(self) -> Self {
        Self {
            streams: true,
            ..self
        }
    }

    /// Evaluate a staged module without invoking any source or permitting external effects.
    /// The empty plan requires no exports, including ones supplied by native code.
    /// Bind only the services the installed carrier can supply.
    pub fn verify_update_load<const HTTP: bool, const SECRETS: bool>(
        ibc_bytes: &[u8],
    ) -> Result<(), String> {
        let plan = Plan::default();
        match (HTTP, SECRETS) {
            (false, false) => Self::verify_plan_exports(&plan, ibc_bytes),
            (true, false) => Self::verify_sending(&plan, ibc_bytes, &[]),
            (false, true) => Self::verify_keeping(&plan, ibc_bytes, &[]),
            (true, true) => Self::verify_sending_and_keeping(&plan, ibc_bytes, &[]),
        }
    }

    /// Verify bytecode structure, plan source shapes, and that `ibc_bytes` exports every
    /// callable app-source symbol required by `plan`.
    pub fn verify_plan_exports(plan: &Plan, ibc_bytes: &[u8]) -> Result<(), String> {
        Self::verify_partition(plan, ibc_bytes, &[])
    }

    /// Native calls have a separate owner. Verify all remaining exports.
    pub fn verify_partition(
        plan: &Plan,
        ibc_bytes: &[u8],
        native: &[String],
    ) -> Result<(), String> {
        let carrier = Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
        carrier.verify_exports(native)
    }

    /// As [`Self::verify_partition`], for a host that gives `exact:http` a transport.
    pub fn verify_sending(plan: &Plan, ibc_bytes: &[u8], native: &[String]) -> Result<(), String> {
        let carrier = Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
        let carrier = carrier.with_http_transport(std::sync::Arc::new(Unsent))?;
        carrier.verify_exports(native)
    }

    /// As [`Self::verify_partition`], for a host that gives `exact:secrets` a store and
    /// `exact:http` no transport.
    pub fn verify_keeping(plan: &Plan, ibc_bytes: &[u8], native: &[String]) -> Result<(), String> {
        let carrier = Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
        let carrier = carrier.with_secret_store(std::sync::Arc::new(Unkept))?;
        carrier.verify_exports(native)
    }

    /// As [`Self::verify_sending`], for a host that also gives `exact:secrets` a store.
    pub fn verify_sending_and_keeping(
        plan: &Plan,
        ibc_bytes: &[u8],
        native: &[String],
    ) -> Result<(), String> {
        let carrier = Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
        let carrier = carrier.with_http_transport(std::sync::Arc::new(Unsent))?;
        let carrier = carrier.with_secret_store(std::sync::Arc::new(Unkept))?;
        carrier.verify_exports(native)
    }

    /// As [`Self::verify_sending_and_keeping`], for a host with compiled app code (`exact:app` and
    /// `exact:table`) whose target library cannot be loaded on the build host.
    #[cfg(feature = "direct")]
    pub fn verify_sending_with_direct(
        plan: &Plan,
        ibc_bytes: &[u8],
        native: &[String],
        keeps: bool,
    ) -> Result<(), String> {
        let mut carrier =
            Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
        carrier = carrier.with_http_transport(std::sync::Arc::new(Unsent))?;
        if keeps {
            carrier = carrier.with_secret_store(std::sync::Arc::new(Unkept))?;
        }
        carrier.services.direct = Some(DirectBinding::Stub);
        carrier.install_services(None)?;
        carrier.verify_exports(native)
    }

    fn verify_exports(self, native: &[String]) -> Result<(), String> {
        let mut carrier = self;
        for name in native {
            if carrier.sources.remove(name).is_none() {
                return Err(format!("Unknown or repeated native source {name}"));
            }
        }
        let names: Vec<String> = carrier.sources.keys().cloned().collect();
        carrier
            .engine
            .verify_callable_exports(&carrier.bytecode, &names)
            .map_err(|e| e.to_string())
    }

    /// Let the app's `exact:http` import reach `transport`, limited to the `net.fetch` lines
    /// its bytecode carries: a request to any other origin is refused before the transport
    /// sees it. A module without those lines gets no HTTP capability.
    pub fn with_http_transport(
        mut self,
        transport: std::sync::Arc<dyn JsHttpTransport>,
    ) -> Result<Self, String> {
        self.services.http = Some(transport);
        self.install_services(None)?;
        Ok(self)
    }

    /// Let the app's `exact:secrets` import reach `store`, limited to the `secret.keep` lines
    /// its bytecode carries. Without a store, a module that carries those lines is refused.
    pub fn with_secret_store(
        mut self,
        store: std::sync::Arc<dyn crate::capsec_secrets::SecretStore>,
    ) -> Result<Self, String> {
        self.services.secrets = Some(crate::capsec_secrets::bind(store));
        self.install_services(None)?;
        Ok(self)
    }

    /// Install on a fresh carrier for one declared background handler, after the secret store.
    /// The handler may send under the bundle's grants but cannot change kept secrets.
    pub fn with_wake_http(
        mut self,
        handler: &str,
        transport: std::sync::Arc<dyn JsHttpTransport>,
    ) -> Result<Self, String> {
        self.services.http = Some(transport);
        self.install_services(Some(handler))?;
        Ok(self)
    }

    /// Bind `exact:app` direct functions and `exact:table` shared tables from opened compiled
    /// libraries, verifying every required direct function's SHA-256 type digest immediately.
    #[cfg(feature = "direct")]
    pub fn with_direct_libraries(
        mut self,
        libraries: Vec<exact_library_carrier::Library>,
    ) -> Result<Self, String> {
        self.services.direct = Some(DirectBinding::Libraries(libraries));
        self.install_services(None)?;
        Ok(self)
    }

    fn install_services(&mut self, wake: Option<&str>) -> Result<(), String> {
        let module = crate::verified_module(&self.bytecode.bytes).map_err(|e| e.to_string())?;
        let fetch = if self.services.http.is_some() {
            module.fetch
        } else {
            Vec::new()
        };
        let secrets = if self.services.secrets.is_some() {
            module.secrets
        } else {
            Vec::new()
        };
        #[cfg(feature = "direct")]
        let direct_mints = if let Some(binding) = &self.services.direct {
            if module.direct.is_empty() {
                None
            } else {
                let trailer = exact_js_api::direct::DirectTrailer::decode(&module.direct)
                    .ok_or_else(|| {
                        "Invalid direct-function metadata in app.ibc. Rebuild the app.".to_owned()
                    })?;
                Some(match binding {
                    DirectBinding::Libraries(libs) => crate::capsec_direct::bind(&trailer, libs)?,
                    DirectBinding::Stub => crate::capsec_direct::bind_stub(&trailer),
                })
            }
        } else {
            None
        };
        #[cfg(not(feature = "direct"))]
        let has_direct = false;
        #[cfg(feature = "direct")]
        let has_direct = direct_mints.is_some();
        if fetch.is_empty() && secrets.is_empty() && !has_direct {
            return Ok(());
        }
        let lines = fetch.iter().chain(&secrets).cloned().collect::<Vec<_>>();
        let app = exact_grants::GrantSet::parse(&lines.join("\n"))?;
        let policy = exact_grants::policy::AppGrantPolicy {
            app,
            ..exact_grants::policy::AppGrantPolicy::empty()
        }
        .resolve(&Default::default())
        .map_err(|errors| errors.join("; "))?;
        let session = CapSecSession::new(std::sync::Arc::new(policy));
        let gate = crate::CallGate {
            sends: match wake {
                Some(handler) => [(None, handler.to_owned())].into(),
                None => sent_operations(&self.plan).into(),
            },
            armed: Default::default(),
            secrets: None,
        };
        let mut resolver = crate::CapSecResolver::new(session.clone());
        if let Some(transport) = self.services.http.clone().filter(|_| !fetch.is_empty()) {
            resolver = resolver.with_gated_http(transport, gate.armed.clone());
        }
        #[cfg(feature = "direct")]
        if let Some((app_mint, table_mint)) = direct_mints {
            if let Some(mint) = app_mint {
                resolver = resolver.with_direct_app(mint);
            }
            if let Some(mint) = table_mint {
                resolver = resolver.with_direct_table(mint);
            }
        }
        let bind = self.services.secrets.clone();
        let bind = bind.filter(|_| !secrets.is_empty());
        let keeps = bind.map(|bind| (bind, secrets));
        let kept = keeps.clone();
        let owner = session.clone();
        let fetches = !fetch.is_empty();
        let background = wake.is_some();
        let install = move |engine: &mut IbexEngine| {
            if fetches {
                engine.allow_fetch_profile();
            }
            let (mut gate, mut resolver) = (gate.clone(), resolver.clone());
            if let Some((bind, lines)) = &kept {
                let writes = if background {
                    Default::default()
                } else {
                    gate.armed.clone()
                };
                let (mint, watch) = bind(&owner, lines, writes);
                resolver = resolver.with_secrets(mint);
                gate.secrets = Some(watch);
            }
            engine.set_capability_resolver(resolver);
            engine.set_call_gate(gate);
        };
        install(self.engine_mut());
        let http = self.services.http.as_ref();
        self.install_http = Some(Box::new(InstallHttp {
            session,
            replies: http.map_or(Err(NO_REPLY_FILES), |to| to.file_replies()),
            stateless: Box::new(install),
            fetches,
            keeps,
        }));
        Ok(())
    }

    /// Local calls have private realms and share the ordinary carrier's HTTP policy.
    pub(crate) fn engine_for(&self, config: EngineConfig) -> Result<IbexEngine, RuntimeFault> {
        let mut engine = IbexEngine::new(config)?;
        if let Some(install) = &self.install_http {
            (install.stateless)(&mut engine);
        }
        Ok(engine)
    }

    /// Number of times a retired runtime was replaced before an invocation.
    pub fn retire_replacements(&self) -> usize {
        self.retire_replacements
    }

    /// Borrow the underlying [`IbexEngine`].
    pub fn engine(&self) -> &IbexEngine {
        &self.engine
    }

    /// Mutably borrow the underlying [`IbexEngine`] (e.g. to configure clock or diagnostics).
    /// Local calls open their engines with this one's configuration, which the borrower may
    /// replace, so what they kept of the module is dropped.
    pub fn engine_mut(&mut self) -> &mut IbexEngine {
        self.local_cache.set(None);
        // Pending calls have weak references to the old pool. They may finish
        // after the replacement engine has captured a different template.
        self.local_shell.take();
        &mut self.engine
    }

    /// Release idle VM shells held by this carrier while keeping cached `RealmTemplate`s warm.
    pub fn release_idle_vm(&mut self) -> bool {
        let released_main = self.engine.release_idle_vm();
        let released_local = self
            .local_shell
            .get()
            .is_some_and(|slot| slot.borrow_mut().take().is_some());
        released_main || released_local
    }

    /// Names of declared app sources served by this carrier.
    pub fn source_names(&self) -> impl Iterator<Item = &str> {
        self.sources.keys().map(String::as_str)
    }

    /// Access the decoded plan governing this carrier.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The precompiled module behind this carrier.
    pub fn bytecode(&self) -> &[u8] {
        &self.bytecode.bytes
    }

    /// Whether an action sends this call, so that it may send `exact:http` requests.
    pub fn sends<C>(&self, call: &Call<C>, kind: Kind) -> bool {
        self.install_http.as_ref().is_some_and(|http| http.fetches)
            && one_shot(Some((&call.target, kind))).is_some_and(|target| {
                sent_operations(&self.plan)
                    .iter()
                    .any(|(mutation, source)| {
                        mutation.as_deref() == Some(target) && *source == call.source
                    })
            })
    }

    /// Execute one app source call from canonical encoded `exact_plan::Value::List` bytes.
    /// Returns `(reply_bytes, replaced_retired_runtime)`.
    pub fn invoke_bytes(
        &mut self,
        source_name: &str,
        args_bytes: &[u8],
    ) -> Result<(Vec<u8>, bool), RuntimeFault> {
        self.invoke_issued(None, source_name, args_bytes)
    }

    /// `target` is the resource or mutation the engine issued the call for, when it did.
    fn invoke_issued(
        &mut self,
        target: Option<&str>,
        source_name: &str,
        args_bytes: &[u8],
    ) -> Result<(Vec<u8>, bool), RuntimeFault> {
        let source = self
            .sources
            .get(source_name)
            .ok_or_else(|| RuntimeFault::UnknownExport {
                name: source_name.to_owned(),
            })?;
        crate::wire::validate_plan_args_bytes(args_bytes, &self.plan, &source.params)?;
        let replaced = self.engine.replace_retired_runtime();
        if replaced {
            self.retire_replacements += 1;
        }
        let outcome = self.engine.exec_rooted(
            crate::ModuleRef::Carrier(&self.bytecode),
            source_name,
            crate::ArgsInput::ValidatedBytes(args_bytes),
            Some(&source.signature),
            |why| Ok(refused_reply(source.signature.result.as_ref(), why)),
            None,
            target,
        )?;
        Ok((outcome.value_bytes, replaced))
    }

    /// Answer an app source call as an [`exact_engine_api::Reply`].
    pub fn call_reply(&mut self, source: &str, args_bytes: &[u8]) -> Reply {
        self.reply(None, source, args_bytes)
    }

    /// Answer an [`exact_engine_api::Call`] directly as a [`Reply`].
    pub fn answer<C>(&mut self, call: &Call<C>, kind: Kind) -> Reply {
        self.reply(Some((&call.target, kind)), &call.source, &call.args)
    }

    /// Answer a call the engine issued for `target`, a resource or mutation, or for none. Only
    /// a call issued for a mutation an action `send`s may send `exact:http` requests.
    pub fn reply(
        &mut self,
        target: Option<(&str, Kind)>,
        source: &str,
        args_bytes: &[u8],
    ) -> Reply {
        Reply::Called(
            self.invoke_issued(one_shot(target), source, args_bytes)
                .map(|(bytes, _)| bytes)
                .map_err(|fault| fault.to_call_failure(source)),
        )
    }
}

type WorkerRequest = (String, Vec<u8>, mpsc::SyncSender<Reply>);

/// Session-owned off-UI-thread worker running an [`IbexAppCarrier`] on a dedicated thread.
pub struct IbexCarrierWorker {
    send: Option<mpsc::Sender<WorkerRequest>>,
    thread: Option<JoinHandle<()>>,
}

impl IbexCarrierWorker {
    /// Start a dedicated worker thread running precompiled `ibc_bytes` against `plan_bytes`.
    pub fn start(
        plan_bytes: Vec<u8>,
        ibc_bytes: Vec<u8>,
        config: EngineConfig,
        thread_name: &str,
    ) -> Result<Self, String> {
        Self::spawn(plan_bytes, ibc_bytes, config, thread_name, |mut carrier| {
            move |source: &str, args: &[u8]| carrier.call_reply(source, args)
        })
    }

    fn spawn<F: FnMut(&str, &[u8]) -> Reply>(
        plan_bytes: Vec<u8>,
        ibc_bytes: Vec<u8>,
        config: EngineConfig,
        thread_name: &str,
        dispatch: impl FnOnce(IbexAppCarrier) -> F + Send + 'static,
    ) -> Result<Self, String> {
        let (send, recv) = mpsc::channel::<WorkerRequest>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let thread = thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || {
                let res = IbexAppCarrier::from_bytes(&plan_bytes, ibc_bytes, config);
                let _ = ready_tx.send(res.as_ref().map(|_| ()).map_err(Clone::clone));
                if let Ok(carrier) = res {
                    let mut answer = dispatch(carrier);
                    for (source, args, reply_tx) in recv {
                        let _ = reply_tx.send(answer(&source, &args));
                    }
                }
            })
            .map_err(|e| format!("start ibex worker: {e}"))?;
        let started = ready_rx
            .recv()
            .map_err(|_| "ibex worker exited during startup".to_string())
            .and_then(|r| r);
        if let Err(err) = started {
            let _ = thread.join();
            return Err(err);
        }
        Ok(Self {
            send: Some(send),
            thread: Some(thread),
        })
    }

    /// Execute one app call on the carrier worker thread.
    pub fn call(&self, source: String, args: Vec<u8>) -> Reply {
        let closed = || {
            Reply::Called(Err(CallFailure::new(
                CallFailureKind::Unavailable,
                "ibex carrier worker closed",
            )))
        };
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        match self.send.as_ref() {
            Some(tx) if tx.send((source, args, reply_tx)).is_ok() => {
                reply_rx.recv().unwrap_or_else(|_| closed())
            }
            _ => closed(),
        }
    }
}

impl Drop for IbexCarrierWorker {
    fn drop(&mut self) {
        drop(self.send.take());
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_js_api::{CallSignature, JsEngine};
    use exact_js_value::Shape;
    use exact_plan::{builder::PlanBuilder, TypeKind};

    #[test]
    fn carrier_bound_cache_isolates_foreign_stateless_calls() {
        let mod_a = ibex_compile::compile_module_with_exports(
            "export function ping() { return 11; }",
            &ibex_compile::CompileOptions::default(),
        )
        .unwrap();
        let mod_b = ibex_compile::compile_module_with_exports(
            "export function ping() { return 22; }",
            &ibex_compile::CompileOptions::default(),
        )
        .unwrap();
        let mut pb = PlanBuilder::new(0, 0);
        let num = pb.primitive(TypeKind::Number);
        pb.source("ping", &[], num);
        let plan = pb.finish().unwrap();
        let mut carrier =
            IbexAppCarrier::from_plan(plan.clone(), mod_a, EngineConfig::default()).unwrap();
        let empty = Value::list(Vec::new()).to_bytes();
        let (r1, _) = carrier.invoke_bytes("ping", &empty).unwrap();
        assert!(carrier.release_idle_vm());
        assert_eq!(carrier.invoke_bytes("ping", &empty).unwrap().0, r1);
        assert_eq!(carrier.engine().template_captures(), 1);
        let sig = CallSignature {
            args: vec![],
            result: Some(Shape::Number),
        };
        let foreign_mod = exact_js_api::CompiledModule {
            name: "b.js".into(),
            format: exact_js_api::BytecodeFormat::Ibex,
            bytes: mod_b,
        };
        let foreign = carrier
            .engine_mut()
            .call_stateless_bytes(&foreign_mod, "ping", &empty, Some(&sig))
            .unwrap();
        let (r2, _) = carrier.invoke_bytes("ping", &empty).unwrap();
        assert_eq!(r1, r2);
        assert_eq!(r1, Value::Number(11.0).to_bytes());
        assert_eq!(foreign.value_bytes, Value::Number(22.0).to_bytes());

        let mut other =
            IbexAppCarrier::from_plan(plan, foreign_mod.bytes, EngineConfig::default()).unwrap();
        assert_eq!(
            other.invoke_bytes("ping", &empty).unwrap().0,
            foreign.value_bytes
        );
        std::mem::swap(carrier.engine_mut(), other.engine_mut());
        assert_eq!(carrier.invoke_bytes("ping", &empty).unwrap().0, r1);
        assert_eq!(
            other.invoke_bytes("ping", &empty).unwrap().0,
            foreign.value_bytes
        );
    }
}
