//! One actor per session and login (LLP 1192 D1, LLP 1209.001 D1).
//! Only StatefulActor retains the live module between turns.

pub mod http;
mod reads;
pub mod sockets;
mod timers;
pub use reads::ActorRead;
use reads::Reader;

use crate::{
    capsec_secrets::Watch, carrier::local::Host, turn_host, wire::rows::Rows, ArgsInput,
    CachedBytes, IbexAppCarrier, IbexEngine, JsValue, LocalRequest, ModuleRef,
};
use exact_engine_api::{CallFailure, Reply};
use exact_grants::{origin_of, Origin};
use exact_js_api::{
    ActorIdentity, CallOutcome, CallSignature, CompiledModule, EngineConfig, ExecutionMode,
    JsEngine, RuntimeFault,
};
use exact_js_value::Shape;
use exact_plan::Value as PlanValue;
use ibex_vm::{HostRoot, Vm, VmError};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
};
use timers::Timers;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActorState {
    Running,
    ShuttingDown,
    Closed,
}

/// Every call and reply carries the full key and a token renewed on retirement.
/// A guest failure ends only its own ticket. Containment or retirement ends
/// every pending ticket once. Operations belong to the instance because
/// several callers can await the same promise. A throw during a provider pump
/// or an unobserved rejection has no ticket and goes to take_diagnostics.
#[derive(Clone, Debug)]
pub struct ActorInstance(Arc<ActorIdentity>);

impl PartialEq for ActorInstance {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl ActorInstance {
    pub fn identity(&self) -> ActorIdentity {
        *self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorTicket {
    pub instance: ActorInstance,
    pub id: u64,
}

#[derive(Debug)]
pub struct ActorOperation(ActorInstance, u64);

enum Input<'a> {
    Start(&'a str, &'a [u8], &'a CallSignature),
    Module,
    Read(usize),
    Cancel(usize),
    Close,
    Timer(u64),
    Socket(u64, sockets::Heard),
    Fetched(Box<dyn FnOnce(&mut Vm, &mut http::Exchanges)>),
}

struct Pending {
    ticket: ActorTicket,
    source: String,
    result: Option<Shape>,
    reader: Option<Reader>,
}

#[derive(Default)]
struct Diagnostics {
    entries: Vec<(ActorInstance, RuntimeFault)>,
    bytes: usize,
    first_drop: Option<ActorInstance>,
    dropped: u64,
    vm_overflow: u64,
}

struct Realm {
    module: CachedBytes,
    exports: usize,
    rows: Rows,
    clock: bool,
    fixed: Rc<Cell<Option<i64>>>,
    local: Option<Rc<RefCell<Host>>>,
    /// The guest function that runs a timer or takes an event of a socket.
    run: Rc<OnceCell<HostRoot>>,
    _binding: Option<turn_host::BoundCall>,
    pending: Vec<Pending>,
    http: Option<Arc<std::sync::Mutex<http::Exchanges>>>,
    /// Refuses what leaves the actor with a secret that this instance read or wrote.
    secrets: Option<Arc<dyn Watch>>,
}

pub struct IbexActorRuntime {
    mode: ExecutionMode,
    instance: ActorInstance,
    state: ActorState,
    config: EngineConfig,
    engine: Option<IbexEngine>,
    realm: Option<Realm>,
    last_ticket: u64,
    install_http: Option<http::Install>,
    replies: Vec<(ActorTicket, Reply)>,
    /// The pulls that `replies` have waited for.
    pulls: usize,
    reads: Vec<(ActorTicket, ActorRead)>,
    diagnostics: Diagnostics,
    allowed_origins: BTreeSet<Origin>,
    timers: Rc<RefCell<Timers>>,
    sockets: Rc<RefCell<sockets::Sockets>>,
}

impl IbexActorRuntime {
    pub fn new(
        config: EngineConfig,
        account_partition_epoch: u64,
        mode: ExecutionMode,
        allowed_origins: impl IntoIterator<Item = String>,
    ) -> Result<Self, RuntimeFault> {
        let mut engine = IbexEngine::new(config.clone())?;
        if matches!(mode, ExecutionMode::DrivenVerify | ExecutionMode::BuildBake) {
            engine.set_fixed_now_ms(Some(0));
        }
        let mut normalized_origins = BTreeSet::new();
        for raw in allowed_origins {
            let origin = parse_actor_origin(&raw).ok_or_else(|| RuntimeFault::BadArguments {
                detail: format!("invalid allowed origin: {raw}"),
            })?;
            normalized_origins.insert(origin);
        }
        Ok(Self {
            mode,
            instance: ActorInstance(Arc::new(ActorIdentity {
                account_partition_epoch,
                ..Default::default()
            })),
            state: ActorState::Running,
            config,
            engine: Some(engine),
            realm: None,
            last_ticket: 0,
            install_http: None,
            replies: Vec::new(),
            pulls: 0,
            reads: Vec::new(),
            diagnostics: Diagnostics::default(),
            allowed_origins: normalized_origins,
            timers: Rc::default(),
            sockets: Rc::default(),
        })
    }

    pub fn account_partition_epoch(&self) -> u64 {
        self.instance.0.account_partition_epoch
    }

    /// Only the session owner may rebind. Calls with a stale identity are refused.
    pub fn bind(&mut self, identity: ActorIdentity) {
        if identity != self.instance.identity() {
            self.retire();
            *Arc::make_mut(&mut self.instance.0) = identity;
        }
    }

    /// End this instance. Drain terminal replies even after shutdown.
    pub fn retire(&mut self) {
        if self
            .realm
            .as_ref()
            .is_some_and(|r| r.pending.iter().any(|p| p.reader.is_some()))
        {
            self.run_local(Input::Close);
        }
        self.fail(&RuntimeFault::EngineRetired {
            prior_fault: "actor retired".into(),
        });
    }

    fn fail(&mut self, fault: &RuntimeFault) {
        if let Some(realm) = self.realm.take() {
            let refused = realm.secrets.and_then(|s| s.refuse(Err(fault)));
            let fault = refused.as_ref().unwrap_or(fault);
            for call in realm.pending {
                self.replies.push((
                    call.ticket,
                    Reply::Called(Err(fault.to_call_failure(&call.source))),
                ));
            }
        }
        self.instance = ActorInstance(Arc::new(self.instance.identity()));
        self.discard_vm();
    }

    fn discard_vm(&mut self) {
        self.timers.borrow_mut().clear();
        self.sockets.borrow_mut().end();
        if let Some(engine) = &mut self.engine {
            engine.release_idle_vm();
            engine.replace_retired_runtime();
            engine.turn_host = None;
            engine.install_policy = None;
        }
    }

    fn prepare(
        &mut self,
        module: ModuleRef<'_>,
        carrier: Option<&IbexAppCarrier>,
    ) -> Result<(), RuntimeFault> {
        let engine = self.engine.as_mut().unwrap();
        engine.check_engine_and_format(module.module())?;
        let config = carrier.map_or(&self.config, |app| app.engine().config());
        if let Some(realm) = &self.realm {
            if !module.matches(&realm.module) || *config != engine.config {
                return Err(RuntimeFault::EngineRetired {
                    prior_fault: "actor artifact or configuration changed".into(),
                });
            }
            Self::resume(engine);
            return Ok(());
        }
        let bytes = &module.module().bytes;
        let actor = bytes.starts_with(CompiledModule::ACTOR_PROFILE);
        crate::check_profile(bytes, actor.then_some(config))?;
        if *config != engine.config {
            let clock = engine.clock.clone();
            *engine = IbexEngine::new(config.clone())?;
            engine.clock = clock;
        }
        #[cfg(feature = "test-zone")]
        if let Some(crate::clock::Clock::Test(zone)) = carrier.map(|app| &app.engine().clock) {
            engine.clock = crate::clock::Clock::Test(zone.clone());
        }
        engine.counters.reset();
        engine.host_state.borrow_mut().reset_for_turn();
        let verified = crate::verified_module(&module.module().bytes)?;
        let services = carrier.and_then(|app| app.install_http.as_deref());
        let kept = services.and_then(|services| services.actor_secrets());
        crate::refuse_unkept_secrets(&verified, kept.is_some())?;
        let grants = engine.apply_grant_limit(verified.grants);
        let local = carrier.map(Host::open).transpose()?;
        engine.turn_host = local.as_ref().map(|_| turn_host::HostBinding::default());
        let granted = self.sockets.borrow_mut().grant(&verified.sockets);
        granted.map_err(|detail| RuntimeFault::InvalidBytecode { detail })?;
        let calls = timers::Calls::new(self.timers.clone(), self.sockets.clone());
        let run = calls.run.clone();
        if let Some(host) = &local {
            host.borrow_mut().actor = Some(Box::new(calls));
        }
        let binding = engine
            .turn_host
            .as_ref()
            .zip(local.as_ref())
            .map(|(binding, host)| binding.bind(host.clone()));
        let fixed = Rc::new(Cell::new(engine.clock.fixed()));
        let read = fixed.clone();
        let state = engine.host_state.clone();
        let callbacks = crate::prelude_callbacks(state.clone(), grants, move || read.get());
        let (mint, secrets) = kept.unzip();
        let mut http = None;
        if let Some(services) = services {
            let mut policy = crate::CapSecResolver::new(services.session.clone());
            let keeps = mint.is_some();
            if let Some(mint) = mint {
                policy = policy.with_secrets(mint);
            }
            if let Some(install) = self.install_http.filter(|_| services.fetches) {
                http = Some(install(engine, services, policy));
            } else if keeps {
                engine.install_resolver(policy);
            }
        }
        let initial = engine.evaluate_fresh(verified.ibc, grants, state, callbacks)?;
        if let Some(secrets) = &secrets {
            secrets.set_open(true);
        }
        let vm = engine.pooled_vm.as_mut().unwrap();
        // Keep these roots below the contiguous roots for pending calls.
        let rows = Rows::new(vm);
        if let Some(exchanges) = &http {
            exchanges.lock().unwrap().open(vm);
        }
        let exports = vm.push_root(initial);
        self.realm = Some(Realm {
            module: module.cache_key(),
            exports,
            rows,
            clock: grants.clock,
            fixed,
            local,
            run,
            _binding: binding,
            pending: Vec::new(),
            http,
            secrets,
        });
        Ok(())
    }

    fn resume(engine: &mut IbexEngine) {
        engine.counters.reset();
        engine.host_state.borrow_mut().reset_for_turn();
        let fuel = engine.turn_fuel_budget();
        let deadline = engine.deadline();
        let vm = engine.pooled_vm.as_mut().unwrap();
        vm.set_fuel_budget(fuel);
        vm.set_deadline(deadline);
    }

    /// Capture before queueing. Even a restart under the same key has a fresh token.
    pub fn instance(&self) -> ActorInstance {
        self.instance.clone()
    }

    fn admit(&self, instance: &ActorInstance) -> Result<(), RuntimeFault> {
        if self.state != ActorState::Running || instance != &self.instance {
            return Err(RuntimeFault::EngineRetired {
                prior_fault: "inactive actor instance".into(),
            });
        }
        Ok(())
    }

    pub fn start_local_call(
        &mut self,
        instance: &ActorInstance,
        carrier: &IbexAppCarrier,
        source: &str,
        args: &[u8],
    ) -> Result<ActorTicket, RuntimeFault> {
        self.admit(instance)?;
        if self.mode != ExecutionMode::StatefulActor {
            return Err(RuntimeFault::BadArguments {
                detail: "local turns require a stateful actor".into(),
            });
        }
        let signature = carrier.local_signature(source, args)?;
        let id = self
            .last_ticket
            .checked_add(1)
            .ok_or_else(|| RuntimeFault::runtime_error("actor ticket limit reached"))?;
        self.guarded(|a| a.prepare(ModuleRef::Carrier(&carrier.bytecode), Some(carrier)))?;
        self.last_ticket = id;
        let ticket = ActorTicket {
            instance: instance.clone(),
            id,
        };
        self.realm.as_mut().unwrap().pending.push(Pending {
            ticket: ticket.clone(),
            source: source.into(),
            result: signature.result.clone(),
            reader: None,
        });
        self.run_local(Input::Start(source, args, signature));
        Ok(ticket)
    }

    pub fn take_requests(&mut self) -> Vec<(ActorOperation, LocalRequest)> {
        let Some(host) = self.realm.as_ref().and_then(|r| r.local.as_ref()) else {
            return Vec::new();
        };
        host.borrow_mut()
            .requests
            .drain(..)
            .map(|r| (ActorOperation(self.instance(), r.id), r))
            .collect()
    }

    /// The answers of the calls that ended. They stay here while the owner of an iterator has a
    /// value to accept, so that a mutation ends after the values that were ready before it.
    pub fn take_replies(&mut self) -> Vec<(ActorTicket, Reply)> {
        if self.pulls < reads::PULLS_BEFORE_REPLY && self.awaits_pull() {
            return Vec::new();
        }
        self.pulls = 0;
        std::mem::take(&mut self.replies)
    }

    /// The answers that `take_replies` has yet to give, in the order in which their calls ended.
    pub fn replies(&self) -> &[(ActorTicket, Reply)] {
        &self.replies
    }

    pub fn complete(&mut self, operation: &ActorOperation, result: Result<Vec<u8>, String>) {
        self.complete_reply(operation, result.map_err(Host::unavailable));
    }

    pub fn complete_reply(
        &mut self,
        operation: &ActorOperation,
        result: Result<Vec<u8>, CallFailure>,
    ) {
        let ActorOperation(instance, id) = operation;
        if &self.instance != instance {
            return;
        }
        let host = self.realm.as_ref().unwrap().local.as_ref().unwrap();
        if host.borrow_mut().complete(*id, result).is_err() {
            return;
        }
        self.run_local(Input::Module);
    }

    /// Keep the first 64 diagnostics within the console byte limit. Drop the
    /// first that exceeds either limit and all later entries until drained.
    /// Retirement preserves this bounded log. The first dropped entry's
    /// instance identifies the overflow even if the VM has since retired.
    pub fn take_diagnostics(&mut self) -> Vec<(ActorInstance, RuntimeFault)> {
        let mut log = std::mem::take(&mut self.diagnostics);
        if let Some(instance) = log.first_drop {
            let message = match (log.dropped, log.vm_overflow) {
                (0, n) => format!("{n} more unhandled rejections"),
                (n, 0) => format!("{n} actor diagnostics dropped"),
                (n, r) => {
                    let total = n.saturating_add(r);
                    format!("{total} actor diagnostics dropped ({r} omitted by the VM)")
                }
            };
            log.entries
                .push((instance, RuntimeFault::runtime_error(message)));
        }
        log.entries
    }

    fn guarded<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<T, RuntimeFault>,
    ) -> Result<T, RuntimeFault> {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self)))
            .unwrap_or_else(|_| {
                Err(RuntimeFault::EngineRetired {
                    prior_fault: "actor runtime panicked".into(),
                })
            });
        if let Err(fault) = &result {
            if fault.retires_vm() {
                self.fail(fault);
            } else if self.realm.is_none() {
                // Discard the initializer's timers and sockets. Calls already
                // queued for this instance can still start a fresh realm.
                self.discard_vm();
            }
        }
        result
    }

    fn run_local(&mut self, input: Input<'_>) {
        // Once a ticket is issued, even a trap is delivered through take_replies.
        let _ = self.guarded(|a| {
            let realm = a.realm.as_mut().unwrap();
            let host = realm.local.as_ref().unwrap();
            let engine = a.engine.as_mut().unwrap();
            if !matches!(input, Input::Start(..)) {
                Self::resume(engine);
            }
            let mut turn = Turn {
                vm: engine.pooled_vm.as_mut().unwrap(),
                config: &engine.config,
                instance: &a.instance,
                diagnostics: &mut a.diagnostics,
                secrets: realm.secrets.as_deref(),
            };
            let base = realm.exports + 1;
            if let Input::Start(source, args, sig) = input {
                let result = turn.invoke(realm.exports, source, ArgsInput::Bytes(args), Some(sig));
                let i = realm.pending.len() - 1;
                let started = result.and_then(|root| {
                    let reader = turn.iterator(root)?;
                    if reader {
                        realm.pending[i].reader = Some(Reader::default());
                        a.reads
                            .push((realm.pending[i].ticket.clone(), ActorRead::Open));
                    }
                    // The first root holds the answer or iterator. The second holds next().
                    turn.vm.push_root(JsValue::UNDEFINED);
                    Ok(())
                });
                if let Err(fault) = started {
                    turn.vm.pop_roots(base + i * 2);
                    a.replies
                        .push(turn.finish(&mut realm.pending, i, Err(fault))?);
                }
            } else if let Input::Read(i) | Input::Cancel(i) = input {
                let root = base + 2 * i;
                if matches!(input, Input::Cancel(_)) {
                    turn.close(root)?;
                    realm.pending.swap_remove(i);
                    turn.remove(root);
                } else if let Err(fault) = turn.next(root) {
                    turn.close_after(root, &fault)?;
                    a.replies
                        .push(turn.finish(&mut realm.pending, i, Err(fault))?);
                    turn.remove(root);
                } else {
                    realm.pending[i].reader.as_mut().unwrap().waiting = true;
                }
            } else if matches!(input, Input::Close) {
                for (i, pending) in realm.pending.iter().enumerate() {
                    if pending.reader.is_some() {
                        turn.close(base + i * 2)?;
                    }
                }
                turn.park();
                return Ok(());
            } else {
                let pumped = match input {
                    Input::Fetched(settle) => {
                        settle(turn.vm, &mut realm.http.as_ref().unwrap().lock().unwrap());
                        Ok(JsValue::UNDEFINED)
                    }
                    Input::Timer(id) => turn.run(realm.run.get(), id, None),
                    Input::Socket(id, heard) => turn.run(realm.run.get(), id, Some(heard)),
                    _ => Host::invoke(
                        turn.vm,
                        turn.config,
                        realm.exports,
                        "__exactLocalPump",
                        0..0,
                    ),
                };
                if let Err(fault) = turn.drain(pumped) {
                    if fault.retires_vm() {
                        return Err(fault);
                    }
                    turn.report(fault);
                }
                if host.borrow_mut().response.take().is_some() {
                    turn.report(RuntimeFault::runtime_error(
                        "local pump did not consume its reply",
                    ));
                }
            }
            // A getter can settle another promise, so scan again after each answer.
            loop {
                let ready = realm.pending.iter().enumerate().position(|(i, call)| {
                    let mut root = base + 2 * i;
                    if let Some(reader) = &call.reader {
                        if !reader.waiting {
                            return false;
                        }
                        root += 1;
                    }
                    !turn_host::promise_pending(turn.vm, turn.vm.root_at(root))
                });
                let i = match ready {
                    Some(i) => i,
                    None if !host.borrow().pending.is_empty()
                        || a.timers.borrow().waiting()
                        || a.sockets.borrow().waiting()
                        || realm
                            .http
                            .as_ref()
                            .is_some_and(|h| h.lock().unwrap().pending()) =>
                    {
                        break
                    }
                    // An iterator may wait for another call of the same actor.
                    None => match realm.pending.iter().position(|p| p.reader.is_none()) {
                        Some(i) => i,
                        None => break,
                    },
                };
                let root = base + 2 * i;
                let call = &mut realm.pending[i];
                let result = if let Some(reader) = &mut call.reader {
                    match turn.step(
                        root,
                        &call.source,
                        call.result.as_ref(),
                        &mut realm.rows,
                        reader,
                    ) {
                        Ok(read) => {
                            let end = matches!(read, ActorRead::End);
                            a.reads.push((call.ticket.clone(), read));
                            if end {
                                realm.pending.swap_remove(i);
                                turn.remove(root);
                            }
                            continue;
                        }
                        Err(fault) => {
                            // A completed iterator needs no return(), even if it was empty.
                            if reader.waiting {
                                turn.close_after(root, &fault)?;
                            }
                            Err(fault)
                        }
                    }
                } else {
                    turn.encode(root, &call.source, call.result.as_ref(), &mut realm.rows)
                };
                a.replies.push(turn.finish(&mut realm.pending, i, result)?);
                turn.remove(root);
            }
            turn.park();
            Ok(())
        });
    }

    pub fn state(&self) -> ActorState {
        self.state
    }

    pub fn mode(&self) -> ExecutionMode {
        self.mode
    }

    pub fn live_vm_count(&self) -> usize {
        self.engine.as_ref().map_or(0, JsEngine::live_vm_count)
    }

    /// Checks whether `origin` is permitted by this actor's declared network grants.
    pub fn check_origin_grant(&self, url: &str) -> Result<(), RuntimeFault> {
        if !matches!(
            self.mode,
            ExecutionMode::StatefulActor | ExecutionMode::DrivenVerify
        ) {
            return Err(RuntimeFault::ForbiddenGlobal {
                name: "fetch".into(),
            });
        }
        let origin = parse_actor_origin(url).ok_or_else(|| RuntimeFault::BadArguments {
            detail: format!("invalid URL origin: {url}"),
        })?;
        if !self.allowed_origins.contains(&origin) {
            return Err(RuntimeFault::ForbiddenGlobal {
                name: format!("fetch({}://{}:{})", origin.scheme, origin.host, origin.port),
            });
        }
        Ok(())
    }

    /// Execute a turn on the instance captured at dispatch.
    /// In `BuildBake` mode, any clock or entropy read taints and refuses the call (`LLP 1209.001` D1).
    pub fn call_turn(
        &mut self,
        instance: &ActorInstance,
        module: &CompiledModule,
        export: &str,
        args: &[PlanValue],
        signature: Option<&CallSignature>,
    ) -> Result<(ActorInstance, CallOutcome), RuntimeFault> {
        self.admit(instance)?;
        if self.mode == ExecutionMode::StatefulActor {
            return self.guarded(|a| {
                a.prepare(ModuleRef::Borrowed(module), None)?;
                let engine = a.engine.as_mut().unwrap();
                let realm = a.realm.as_mut().unwrap();
                let exports = realm.exports;
                let mut turn = Turn {
                    vm: engine.pooled_vm.as_mut().unwrap(),
                    config: &engine.config,
                    instance,
                    diagnostics: &mut a.diagnostics,
                    secrets: None,
                };
                let bytes = turn
                    .invoke(exports, export, ArgsInput::Values(args), signature)
                    .and_then(|root| {
                        let shape = signature.and_then(|s| s.result.as_ref());
                        turn.encode(root, export, shape, &mut realm.rows)
                    });
                turn.vm.pop_roots(exports + 1);
                if !bytes.as_ref().is_err_and(|fault| fault.retires_vm()) {
                    turn.park();
                }
                Ok((instance.clone(), engine.outcome(bytes?, &engine.host_state)))
            });
        }
        let engine = self.engine.as_mut().unwrap();
        if self.mode != ExecutionMode::StatelessCall {
            crate::check_profile(&module.bytes, None)?;
        }
        let outcome = engine.call_stateless(module, export, args, signature)?;
        if self.mode == ExecutionMode::BuildBake
            && (outcome.entropy_draws > 0 || outcome.clock_reads > 0)
        {
            return Err(RuntimeFault::ForbiddenGlobal {
                name: "render=build tainted by a clock or entropy read".into(),
            });
        }
        Ok((instance.clone(), outcome))
    }

    /// Move `Date`, `performance` and the timers of a fixed clock that starts at the epoch.
    pub fn advance_clock_ms(&mut self, delta_ms: i64) {
        let now = self.engine.as_ref().and_then(|e| e.clock.fixed());
        let now = now.unwrap_or(0).saturating_add(delta_ms.max(0));
        self.drive_timers(now as f64);
        if let Some(engine) = &mut self.engine {
            if let Some(realm) = &self.realm {
                engine.clock = crate::clock::Clock::Fixed(now);
                realm.fixed.set(Some(now));
                let vm = engine.pooled_vm.as_mut().unwrap();
                crate::clock::bind(vm, realm.clock, &engine.clock, engine.counters.clone());
            } else {
                engine.set_fixed_now_ms(Some(now));
            }
        }
    }

    /// Orderly `LLP 1192` D4 shutdown: refuses new turns, cancels pending timers, and drops the VM.
    pub fn begin_shutdown(&mut self) {
        self.state = ActorState::ShuttingDown;
        self.retire();
        self.engine = None;
        self.state = ActorState::Closed;
    }
}

struct Turn<'a> {
    vm: &'a mut Vm,
    config: &'a EngineConfig,
    instance: &'a ActorInstance,
    diagnostics: &'a mut Diagnostics,
    secrets: Option<&'a dyn Watch>,
}

impl Turn<'_> {
    fn finish(
        &self,
        pending: &mut Vec<Pending>,
        i: usize,
        result: Result<Vec<u8>, RuntimeFault>,
    ) -> Result<(ActorTicket, Reply), RuntimeFault> {
        let reply = match self.screened(result) {
            Ok(bytes) => Ok(bytes),
            Err(fault) if fault.retires_vm() => return Err(fault),
            Err(fault) => Err(fault.to_call_failure(&pending[i].source)),
        };
        Ok((pending.swap_remove(i).ticket, Reply::Called(reply)))
    }

    /// `result`, or why it must not leave the actor. A fault that ends the VM keeps its kind, and
    /// `fail` checks its text.
    fn screened(&self, result: Result<Vec<u8>, RuntimeFault>) -> Result<Vec<u8>, RuntimeFault> {
        let Some(secrets) = self.secrets else {
            return result;
        };
        let outcome = match &result {
            Ok(bytes) => Ok((bytes.as_slice(), &[][..])),
            Err(fault) if fault.retires_vm() => return result,
            Err(fault) => Err(fault),
        };
        secrets.refuse(outcome).map_or(result, Err)
    }

    fn invoke(
        &mut self,
        exports: usize,
        source: &str,
        args: ArgsInput<'_>,
        sig: Option<&CallSignature>,
    ) -> Result<usize, RuntimeFault> {
        let shapes = sig.map(|s| s.args.as_slice());
        let params = match args {
            ArgsInput::Values(values) => crate::encode_plan_args_to_vm(self.vm, values, shapes),
            ArgsInput::Bytes(bytes) | ArgsInput::ValidatedBytes(bytes) => {
                crate::decode_plan_bytes_args_to_vm(self.vm, bytes, shapes)
            }
        }?;
        let saved = params.start;
        let value = Host::invoke(self.vm, self.config, exports, source, params);
        self.vm.pop_roots(saved);
        let root = value.map(|v| self.vm.push_root(v));
        self.drain(root).inspect_err(|_| self.vm.pop_roots(saved))
    }

    fn run(
        &mut self,
        run: Option<&HostRoot>,
        id: u64,
        heard: Option<sockets::Heard>,
    ) -> Result<JsValue, RuntimeFault> {
        let saved = self.vm.push_root(JsValue::from_f64(id as f64));
        let pushed = heard.map_or(Ok(()), |heard| heard.push(self.vm));
        // The event's data can move what the heap holds, so read the function after it.
        let run = run.and_then(|run| self.vm.read_host_root(run));
        let run = run.expect("the guest set this timer or opened this socket");
        let args = self.vm.roots.handles[saved..].to_vec();
        let result = pushed.and_then(|()| {
            let called = self.vm.call_value(run, JsValue::UNDEFINED, &args);
            called.map_err(|error| crate::exc_fault(self.config, crate::exc_facts(self.vm, error)))
        });
        self.vm.pop_roots(saved);
        result
    }

    fn encode(
        &mut self,
        root: usize,
        source: &str,
        shape: Option<&Shape>,
        rows: &mut Rows,
    ) -> Result<Vec<u8>, RuntimeFault> {
        let value = self.vm.root_at(root);
        self.vm.mark_promise_rejection_observed(value);
        let result =
            crate::unwrap_promise(self.vm, value, source, self.config).and_then(|v| match shape {
                Some(shape) => rows
                    .encode(self.vm, source, v, shape, self.config.memory_limit_bytes)
                    .map_err(Host::encode_fault),
                None => Host::encode(self.vm, self.config, v, None),
            });
        self.drain(result)
    }

    fn report(&mut self, fault: RuntimeFault) {
        let refused = self.secrets.and_then(|s| s.refuse(Err(&fault)));
        let fault = refused.unwrap_or(fault);
        // Reserve space for both counts, even at u64::MAX. Charge the
        // allocated strings, including an application error's optional code.
        const TEXT_LIMIT: usize = crate::host::CONSOLE_BYTES_PER_CALL - 128;
        const ENTRY_LIMIT: usize = 64;
        let log = &mut *self.diagnostics;
        let bytes = match &fault {
            RuntimeFault::RuntimeError {
                detail,
                source_code,
            } => detail.capacity() + source_code.as_ref().map_or(0, String::capacity),
            _ => fault.to_string().len(),
        };
        if log.first_drop.is_some()
            || log.entries.len() == ENTRY_LIMIT
            || bytes > TEXT_LIMIT - log.bytes
        {
            log.first_drop.get_or_insert_with(|| self.instance.clone());
            log.dropped = log.dropped.saturating_add(1);
        } else {
            log.bytes += bytes;
            log.entries.push((self.instance.clone(), fault));
        }
    }

    fn park(&mut self) {
        self.vm.set_deadline(None);
        let (reasons, overflow) = self.vm.take_unhandled_rejections();
        for reason in reasons {
            let text = self.vm.inspect_thrown(reason).summary;
            self.report(RuntimeFault::runtime_error(crate::one_line(&text)));
        }
        if overflow > 0 {
            let log = &mut *self.diagnostics;
            log.first_drop.get_or_insert_with(|| self.instance.clone());
            log.vm_overflow = log.vm_overflow.saturating_add(overflow as u64);
        }
    }

    // Keep draining after a guest throw so its remaining jobs cannot escape
    // into the next turn. A containment fault always takes precedence.
    fn drain<T>(&mut self, mut result: Result<T, RuntimeFault>) -> Result<T, RuntimeFault> {
        loop {
            if result.as_ref().is_err_and(|f| f.retires_vm()) {
                return result;
            }
            let vm = &mut *self.vm;
            let jobs = vm.drain_microtasks();
            let timed = vm.budget_exhausted() || matches!(jobs, Err(VmError::BudgetExceeded));
            let oom = vm.memory_exhausted() || matches!(jobs, Err(VmError::OutOfMemory));
            if timed || oom {
                return Err(crate::exc_fault(
                    self.config,
                    crate::ExcFacts::contained(timed, oom),
                ));
            }
            match jobs {
                Ok(()) => return result,
                Err(VmError::Thrown(_)) => {
                    let fault = crate::exc_fault(
                        self.config,
                        crate::exc_facts(vm, vm.roots.pending_exception),
                    );
                    if result.is_ok() || fault.retires_vm() {
                        result = Err(fault);
                    } else {
                        self.report(fault);
                    }
                }
                Err(e) => {
                    return Err(RuntimeFault::EngineRetired {
                        prior_fault: e.to_string(),
                    })
                }
            }
        }
    }
}

fn parse_actor_origin(url: &str) -> Option<Origin> {
    let origin = origin_of(url).ok()?;
    matches!(origin.scheme.as_str(), "https" | "http" | "wss" | "ws").then_some(origin)
}

#[test]
fn runtime_panic_retires_the_live_instance() {
    let mut actor =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let module = exact_js_ibex_compile::compile_module(
        "actor.ts",
        "let n = 0; export function count() { return ++n; }",
    )
    .unwrap();
    let old = actor.instance();
    actor.call_turn(&old, &module, "count", &[], None).unwrap();
    let fault = actor.guarded::<()>(|_| panic!("VM trap")).unwrap_err();
    assert!(matches!(fault, RuntimeFault::EngineRetired { .. }));
    assert_eq!(actor.live_vm_count(), 0);
    assert_ne!(actor.instance(), old);
    let (_, result) = actor
        .call_turn(&actor.instance(), &module, "count", &[], None)
        .unwrap();
    assert_eq!(result.value_bytes, PlanValue::Number(1.).to_bytes());
}

#[test]
fn an_actor_copies_the_rows_it_answered_before() {
    let source = r#"
        let rows = ["a", "b", "c"].map((id) => Object.freeze({ id, price: 1 }));
        export function quotes() { return rows; }
        export function rise() {
            rows = rows.map((row) => row.id === "b" ? Object.freeze({ ...row, price: 2 }) : row);
            return rows;
        }
    "#;
    let module = exact_js_ibex_compile::compile_module("actor.ts", source).unwrap();
    let fields = vec![
        ("id".to_owned(), Shape::String),
        ("price".into(), Shape::Number),
    ];
    let row = Shape::Record(exact_js_value::RecordFields::new(fields));
    let signature = CallSignature {
        args: vec![],
        result: Some(Shape::List(Arc::new(row))),
    };
    let mode = ExecutionMode::StatefulActor;
    let mut actor = IbexActorRuntime::new(EngineConfig::default(), 1, mode, []).unwrap();
    let mut copied = |name: &str| {
        let instance = actor.instance();
        let turn = actor.call_turn(&instance, &module, name, &[], Some(&signature));
        turn.unwrap();
        actor.realm.as_ref().unwrap().rows.copied
    };
    assert_eq!(["quotes"; 3].map(&mut copied), [0, 0, 3]);
    assert_eq!(["rise", "quotes"].map(&mut copied), [0, 2]);
}
