//! Runtime-only precompiled `.ibc` app carrier shared by core, Apple, and Android sessions
//! (`LLP 1208` S1, P9, P12).
//!
//! Every [`IbexAppCarrier`] instance owns its decoded [`Plan`], verified `.ibc` bytecode,
//! declared source signatures, and [`IbexEngine`] with zero process-wide mutable state and
//! zero compile-time/Oxc dependencies.

use crate::{verify_ibc_bytes, CachedEntry, IbexEngine};
use exact_engine_api::{Call, CallFailure, CallFailureKind, Kind, Reply};
use exact_js_api::{BytecodeFormat, CallSignature, CompiledModule, EngineConfig, RuntimeFault};
use exact_js_value::{PlanShapes, Shape};
use exact_plan::{Plan, TypesId, Value};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

pub(crate) mod local;
pub use local::{LocalCall, LocalRequest};

struct SourceSpec {
    params: Vec<TypesId>,
    signature: CallSignature,
}

// Keep the resolver out of hosts that only run local operations.
type InstallHttp = Box<dyn Fn(&mut IbexEngine)>;
type LocalAllowedMap = BTreeMap<String, (Option<Shape>, Shape)>;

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
    install_http: Option<InstallHttp>,
}

/// A resource can call the same source as a mutation. Match both operands of each
/// `send` to distinguish them (LLP 1209.001 D1).
fn sent_operations(plan: &Plan) -> Vec<(String, String)> {
    let mut sends: Vec<(String, String)> = plan
        .actions
        .iter()
        .flat_map(|row| {
            exact_plan::bytecode::instructions_of(plan.code_at(row.body))
                .map_while(Result::ok)
                .filter(|ins| ins.op == exact_plan::Opcode::Send)
                .filter_map(|ins| {
                    let mutation = plan.mutations.get(ins.args[0] as usize)?;
                    let source = plan.str(exact_plan::StrId(ins.args[1] as u32));
                    Some((plan.str(mutation.name).to_owned(), source.to_owned()))
                })
        })
        .collect();
    sends.sort();
    sends.dedup();
    sends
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
        })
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
        let mut carrier =
            Self::from_plan(plan.clone(), ibc_bytes.to_vec(), EngineConfig::default())?;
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
        transport: std::sync::Arc<dyn crate::capsec_carriers::HttpTransport>,
    ) -> Result<Self, String> {
        let lines = crate::fetch_grants(&self.bytecode.bytes).map_err(|e| e.to_string())?;
        if lines.is_empty() {
            return Ok(self);
        }
        let app = exact_grants::GrantSet::parse(&lines.join("\n"))?;
        let policy = exact_grants::policy::AppGrantPolicy {
            app,
            ..exact_grants::policy::AppGrantPolicy::empty()
        }
        .resolve(&Default::default())
        .map_err(|errors| errors.join("; "))?;
        let session = crate::CapSecSession::new(std::sync::Arc::new(policy));
        let operations = std::sync::Arc::new(crate::HttpOperations {
            sends: sent_operations(&self.plan),
            armed: Default::default(),
        });
        let resolver = crate::CapSecResolver::new(session)
            .with_gated_http(transport, operations.armed.clone());
        let install = move |engine: &mut IbexEngine| {
            engine.allow_fetch_profile();
            engine.set_capability_resolver(resolver.clone());
            engine.set_http_operations(operations.clone());
        };
        install(self.engine_mut());
        self.install_http = Some(Box::new(install));
        Ok(self)
    }

    /// Local calls have private realms and share the ordinary carrier's HTTP policy.
    pub(crate) fn engine_for(&self, config: EngineConfig) -> Result<IbexEngine, RuntimeFault> {
        let mut engine = IbexEngine::new(config)?;
        if let Some(install) = &self.install_http {
            install(&mut engine);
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
