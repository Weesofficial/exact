//! Native `ibex3` JavaScript carrier behind [`exact_js_api::JsEngine`] (`LLP 1208` D2–D5).
//!
//! Runtime-only crate (zero compiler / Oxc dependencies — production mobile binaries link
//! ONLY `ibex-vm` + `ibex-seam` + opted-in host crates; P9).
//!
//! Key guarantees:
//! - **Pair C reusable-cage `RealmTemplate` bursts** (D3): compiles/captures one immutable
//!   `RealmTemplate` per verified `.ibc` module with static prelude `HostCap` slots
//!   for console, crypto and clock calls,
//!   verifying top-level init never invokes any prelude capability, and resets a pooled `Vm`
//!   shell in place (~33 µs, zero `mmap`) on every stateless call. Modules that invoke host
//!   capabilities during top-level init automatically fall back to fresh `.ibc` evaluation.
//! - **Direct canonical byte frames** (D2): decodes `exact_plan::Value` bytes directly onto
//!   the `ibex3` VM heap and encodes JS replies directly back to `exact_plan::Value` bytes
//!   using ordinary ECMAScript `[[Get]]` (`LLP 1198.001` D2), eliminating intermediate Rust
//!   `exact_plan::Value` trees.
//! - **Containment**: hard `max_heap_bytes` covering BOTH JS heap objects and external
//!   `ArrayBuffer` backing stores, wall-clock deadline preemption (`vm.set_deadline`),
//!   intrinsic lockdown (`freeze_intrinsics`), disabled `eval`/`Function` (`disable_eval`),
//!   deterministic `DetachedBufferScope` (`BufferOwnership::DetachedOnReturn`), and immediate
//!   VM drop on containment fault (`live_vm_count() == 0`).

pub mod actor;
pub mod capsec;
pub mod capsec_carriers;
pub mod carrier;
pub use actor::{ActorState, IbexActorRuntime, ScheduledTimer};
pub use capsec::{
    BudgetDebit, BudgetLease, CapSecResolver, CapSecSession, DenialReason, DenialRecord,
    DenialSink, RevocationReport,
};
pub use carrier::{IbexAppCarrier, IbexCarrierWorker, LocalCall, LocalRequest};
mod clock;
mod faults;
mod host;
mod runtime;
mod turn_host;
pub use runtime::{signatures_from_plan, IbexRuntime};
pub use turn_host::{TurnCall, TurnHost, PUMP_FUEL, TURN_HOST_GLOBAL};
#[cfg(feature = "intl")]
pub mod intl;
mod web_events;
mod wire;

use crate::faults::{
    exc_facts, exc_fault, one_line, push_frames, reply_fault, resolved_frame_lines, unwrap_promise,
    ExcFacts,
};
use crate::host::{
    install_prelude_globals, prelude_callbacks, CallHostState, SessionCrypto, TurnCounters,
    PRELUDE_CAP_COUNT,
};
use crate::turn_host::PumpStop;
use crate::wire::{
    decode_plan_bytes_args_to_vm, encode_js_reply_to_plan_bytes, encode_plan_args_to_vm,
    ReplyDecodeErr,
};
use exact_js_api::{
    BytecodeFormat, CallOutcome, CallSignature, CompiledModule, EngineConfig, JsEngine,
    RuntimeFault, StatelessGrants,
};
use exact_plan::Value as PlanValue;
use ibex_bc::verify_module_header;
use ibex_heap::{CellHeader, CellKind};
use ibex_seam::direct::{BufferOwnership, DetachedBufferScope};
use ibex_value::Value as JsValue;
use ibex_vm::cap_table::CapSlot;
use ibex_vm::modules_rt::RuntimeProfile;
use ibex_vm::object::get_prop_result;
use ibex_vm::realm_template::RealmTemplate;
use ibex_vm::{Vm, VmConfig, VmError};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(debug_assertions)]
type DiagnosticSink = Box<dyn Fn(&str, &str) + Send>;

/// Finite per-turn instruction fuel backstop enforced when `runaway_timeout_ms == 0`
/// so infinite loops still halt cleanly without overriding an explicit wall-clock deadline
/// (`LLP 1208` D5).
const DEFAULT_TURN_FUEL_BUDGET: u64 = 50_000_000;

enum CachedModule {
    Template {
        template: RealmTemplate,
        prelude_slots: Vec<CapSlot>,
        turn_slot: Option<CapSlot>,
        template_ext_len: usize,
    },
    FreshEval,
}

// An engine can move between carriers through engine_mut. Its template
// belongs to the exact immutable artifact, including the grants trailer.
#[derive(Clone, Copy)]
enum ModuleRef<'a> {
    Borrowed(&'a CompiledModule),
    Carrier(&'a Rc<CompiledModule>),
}

enum CachedBytes {
    Owned(Vec<u8>),
    Carrier(Rc<CompiledModule>),
}

impl<'a> ModuleRef<'a> {
    fn module(self) -> &'a CompiledModule {
        match self {
            Self::Borrowed(module) => module,
            Self::Carrier(module) => module,
        }
    }

    fn matches(self, cached: &CachedBytes) -> bool {
        match (self, cached) {
            (Self::Carrier(module), CachedBytes::Carrier(owner)) => Rc::ptr_eq(module, owner),
            (Self::Borrowed(module), CachedBytes::Owned(bytes)) => module.bytes == *bytes,
            _ => false,
        }
    }

    fn cache_key(self) -> CachedBytes {
        match self {
            Self::Borrowed(module) => CachedBytes::Owned(module.bytes.clone()),
            Self::Carrier(module) => CachedBytes::Carrier(Rc::clone(module)),
        }
    }
}

struct CachedEntry {
    bytes: CachedBytes,
    grants: StatelessGrants,
    module: CachedModule,
}

/// Check the IBC header and every section's bounds before creating a VM.
/// Only the optional Exact grant section may follow the Ibex sections.
pub fn verify_ibc_bytes(bytes: &[u8]) -> Result<(), RuntimeFault> {
    verified_module(bytes).map(drop)
}

/// The `net.fetch` grant lines a verified module carries for its HTTP capability.
pub fn fetch_grants(bytes: &[u8]) -> Result<Vec<String>, RuntimeFault> {
    verified_module(bytes).map(|module| module.fetch)
}

/// The `(mutation, source)` calls allowed to send `exact:http` requests, and the flag the
/// carrier reads.
pub(crate) struct HttpOperations {
    pub(crate) sends: Vec<(String, String)>,
    pub(crate) armed: Arc<std::sync::atomic::AtomicBool>,
}

/// Shuts the HTTP gate again when the operation returns or unwinds.
pub(crate) struct HttpArmed(Option<Arc<std::sync::atomic::AtomicBool>>);

impl Drop for HttpArmed {
    fn drop(&mut self) {
        if let Some(armed) = &self.0 {
            armed.store(false, Ordering::Release);
        }
    }
}

struct VerifiedModule<'a> {
    ibc: &'a [u8],
    grants: StatelessGrants,
    fetch: Vec<String>,
}

fn verified_module(bytes: &[u8]) -> Result<VerifiedModule<'_>, RuntimeFault> {
    let invalid = |detail: String| RuntimeFault::InvalidBytecode {
        detail: format!("invalid ibex3 bytecode: {detail}"),
    };
    let view = verify_module_header(bytes).map_err(|e| invalid(e.to_string()))?;
    let end = ibc_end(&view).ok_or_else(|| invalid("unbounded last section".into()))?;
    let Some((grants, fetch)) = bytes.get(end..).and_then(StatelessGrants::decode) else {
        return Err(invalid(format!(
            "{} bytes after the last section, which ends at {end}",
            bytes.len().saturating_sub(end)
        )));
    };
    Ok(VerifiedModule {
        ibc: &bytes[..end],
        grants,
        fetch,
    })
}

/// IBC v2 layout sizes `ibex-bc` keeps private: a function's compact metadata entry, its
/// overflow entry, and the debug header's bit for four-byte stream offsets.
const SMALL_FUNC_META_SIZE: usize = 12;
const OVERFLOW_FUNC_META_SIZE: usize = 28;
const DEBUG_WIDE_OFFSETS: u32 = 1 << 31;

/// Where a verified artifact's last section ends: the compact function table (its entries,
/// the overflow entries and, under `IBC_FLAG_FUNC_PACKAGES`, a package id per function), then
/// the debug section (`IBC_FLAG_HAS_DEBUG`) and the capability manifest
/// (`IBC_FLAG_CAP_MANIFEST`), each present only when its flag is set, in the order
/// `ModuleBuilder::finish` writes them. Where the debug section begins is read from
/// `ModuleView::debug_section_off` as well; a disagreement means the sizes above no longer
/// match the format, and the artifact is refused.
fn ibc_end(view: &ibex_bc::ModuleView<'_>) -> Option<usize> {
    let read = |at: usize| -> Option<usize> {
        let word = view.bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(word.try_into().ok()?) as usize)
    };
    let header = &view.header;
    let functions = header.num_functions as usize;
    let overflow_at =
        (header.funcs_off as usize).checked_add(functions.checked_mul(SMALL_FUNC_META_SIZE)?)?;
    let overflows = read(overflow_at)?;
    let mut end = overflow_at
        .checked_add(4)?
        .checked_add(overflows.checked_mul(OVERFLOW_FUNC_META_SIZE)?)?;
    if header.flags & ibex_bc::IBC_FLAG_FUNC_PACKAGES != 0 {
        end = end.checked_add(functions.checked_mul(4)?)?;
    }
    if header.flags & ibex_bc::IBC_FLAG_HAS_DEBUG != 0 {
        if view.debug_section_off()? != end {
            return None;
        }
        // A source string id, then the stream length with the wide-offsets bit.
        let stream_word = read(end.checked_add(4)?)? as u32;
        let stream = (stream_word & !DEBUG_WIDE_OFFSETS) as usize;
        end = end.checked_add(8)?;
        if stream > 0 {
            let stride = if stream_word & DEBUG_WIDE_OFFSETS != 0 {
                4
            } else {
                2
            };
            end = end.checked_add(functions.checked_add(1)?.checked_mul(stride)?)?;
        }
        if header.flags & ibex_bc::IBC_FLAG_DEBUG_FUNC_FILE != 0 {
            end = end.checked_add(functions.checked_mul(4)?)?;
        }
        end = end.checked_add(stream)?;
    }
    if header.flags & ibex_bc::IBC_FLAG_CAP_MANIFEST != 0 {
        let caps = read(end.checked_add(4)?)?;
        end = end.checked_add(8)?;
        // Each capability is a package id and a spec, each a `u32` length and its bytes.
        for _ in 0..caps.checked_mul(2)? {
            end = end.checked_add(4)?.checked_add(read(end)?)?;
        }
    }
    Some(end)
}

/// Native `ibex3` stateless carrier implementing [`JsEngine`].
pub struct IbexEngine {
    config: EngineConfig,
    counters: Arc<TurnCounters>,
    host_state: Rc<RefCell<CallHostState>>,
    retired: Option<String>,
    pooled_vm: Option<Vm>,
    pooled_env_key: Option<StatelessGrants>,
    cached: Option<CachedEntry>,
    template_resets: u64,
    fresh_fallbacks: u64,
    template_captures: u64,
    turn_external_start: Option<usize>,
    last_fuel_spent: u64,
    last_charged_bytes: usize,
    fixed_now_ms: Option<i64>,
    runtime_profile: RuntimeProfile,
    install_policy: Option<Box<dyn Fn(&mut Vm) + Send>>,
    http_operations: Option<Arc<HttpOperations>>,
    turn_host: Option<turn_host::HostBinding>,
    web_events: bool,
    last_pumps: u64,
    #[cfg(feature = "intl")]
    intl_provider: Option<crate::intl::IntlProvider>,
    #[cfg(debug_assertions)]
    record_diagnostics: Option<DiagnosticSink>,
    /// Unit tests set a template reset's per-call fuel to place a fault at an exact unit.
    #[cfg(test)]
    turn_fuel_override: Option<u64>,
}

impl IbexEngine {
    /// Creates a new `ibex3` carrier with `config`.
    pub fn new(config: EngineConfig) -> Result<Self, RuntimeFault> {
        let crypto = Arc::new(Mutex::new(SessionCrypto::new(config.agent_seed)));
        let counters = Arc::new(TurnCounters::default());
        let host_state = Rc::new(RefCell::new(CallHostState::new(crypto, counters.clone())));
        Ok(Self {
            counters,
            host_state,
            config,
            retired: None,
            pooled_vm: None,
            pooled_env_key: None,
            cached: None,
            template_resets: 0,
            fresh_fallbacks: 0,
            template_captures: 0,
            turn_external_start: None,
            last_fuel_spent: 0,
            last_charged_bytes: 0,
            fixed_now_ms: None,
            runtime_profile: RuntimeProfile::CORE,
            install_policy: None,
            http_operations: None,
            turn_host: None,
            web_events: true,
            last_pumps: 0,
            #[cfg(feature = "intl")]
            intl_provider: None,
            #[cfg(debug_assertions)]
            record_diagnostics: None,
            #[cfg(test)]
            turn_fuel_override: None,
        })
    }

    /// Release the idle pooled VM shell while keeping the cached `RealmTemplate` warm so the
    /// next call still skips module evaluation.
    pub fn release_idle_vm(&mut self) -> bool {
        self.pooled_env_key = None;
        self.pooled_vm.take().is_some()
    }

    // A fresh evaluation owns its whole VM. A reset owns only the external slots
    // beyond the template, even if an export or a reply getter threw.
    fn finish_turn(&mut self) {
        let Some(start) = self.turn_external_start else {
            self.release_idle_vm();
            return;
        };
        if let Some(vm) = self.pooled_vm.as_mut() {
            vm.set_deadline(None);
            if self.pooled_env_key.is_none() {
                vm.host_env_mut().rng = None;
            }
            for id in start..vm.heap.externals_ref().len() {
                vm.heap.release_external(id as u32);
            }
        }
    }

    /// Send `exact:http` requests only while one of `operations` runs: module evaluation,
    /// every other export and a call issued for any other target find the gate shut.
    pub(crate) fn set_http_operations(&mut self, operations: Arc<HttpOperations>) {
        self.http_operations = Some(operations);
    }

    /// Open the gate for `export` when the engine issued it for `target`, a mutation an
    /// action sends through it.
    pub(crate) fn http_gate(&self, target: Option<&str>, export: &str) -> HttpArmed {
        HttpArmed(
            self.http_operations
                .as_ref()
                .filter(|ops| {
                    target.is_some_and(|target| {
                        ops.sends
                            .binary_search_by(|(m, s)| {
                                (m.as_str(), s.as_str()).cmp(&(target, export))
                            })
                            .is_ok()
                    })
                })
                .map(|ops| {
                    ops.armed.store(true, Ordering::Release);
                    ops.armed.clone()
                }),
        )
    }

    /// Install the session policy before evaluating any more app bytecode. A policy-bearing
    /// module may issue host calls at top level, so it is evaluated once in its live VM.
    pub fn set_capability_resolver(&mut self, resolver: CapSecResolver) {
        self.cached = None;
        self.release_idle_vm();
        self.install_policy = Some(Box::new(move |vm| {
            vm.set_cap_resolver(Box::new(resolver.clone()));
            vm.lockdown_intrinsics_with_options(true);
        }));
    }

    /// Pin the Unix epoch milliseconds and use UTC for local dates across calls.
    pub fn with_fixed_now_ms(mut self, epoch_ms: i64) -> Self {
        self.set_fixed_now_ms(Some(epoch_ms));
        self
    }

    /// Update the fixed clock. Passing `None` restores the system clock and zone.
    pub fn set_fixed_now_ms(&mut self, epoch_ms: Option<i64>) {
        if self.fixed_now_ms != epoch_ms {
            self.fixed_now_ms = epoch_ms;
            self.cached = None;
            self.release_idle_vm();
        }
    }

    /// Install the `__exact_turn_host` capability in every realm this engine makes, for calls
    /// made with [`IbexEngine::call_with_turn_host`] (`turn_host` module).
    pub fn with_turn_host(mut self) -> Self {
        // A template kept before has no turn-host slot.
        self.turn_host = Some(turn_host::HostBinding::default());
        self.cached = None;
        self.release_idle_vm();
        self
    }

    /// Open every realm without `DOMException`, `Event`, `EventTarget`, `AbortSignal` and
    /// `AbortController`, for a package whose platform units leave them out: in such a realm
    /// `typeof AbortController` is `"undefined"`, as it is where the package was recorded.
    pub fn without_web_events(mut self) -> Self {
        // A template kept before holds the classes.
        self.web_events = false;
        self.cached = None;
        self.release_idle_vm();
        self
    }

    /// Pump exports the most recent turn-host call made.
    pub fn last_pumps(&self) -> u64 {
        self.last_pumps
    }

    /// Configure the native `.ibc` runtime profile enforced at module load time
    /// (`manifest.required_profiles ⊆ profile`).
    pub fn with_runtime_profile(mut self, profile: RuntimeProfile) -> Self {
        // Module loading checks the profile. A reset would skip that check.
        self.runtime_profile = profile;
        self.cached = None;
        self.release_idle_vm();
        self
    }

    /// Let a module bind `exact:http`; the capability resolver decides each request.
    pub(crate) fn allow_fetch_profile(&mut self) {
        self.runtime_profile = self.runtime_profile.with(ibex_bc::PROFILE_FETCH);
        self.cached = None;
        self.release_idle_vm();
    }

    /// Attach an immutable `.postcard` `icu4x` `BufferProvider` catalogue (opt-in `intl` feature).
    #[cfg(feature = "intl")]
    pub fn with_intl_postcard(mut self, postcard_bytes: &[u8]) -> Result<Self, RuntimeFault> {
        self.intl_provider = Some(crate::intl::IntlProvider::from_postcard(postcard_bytes)?);
        self.runtime_profile = self.runtime_profile.with(ibex_bc::PROFILE_INTL);
        // A template captured before attachment has no Intl globals or prelude slots.
        self.cached = None;
        self.release_idle_vm();
        Ok(self)
    }

    #[cfg(feature = "intl")]
    pub fn intl_provider(&self) -> Option<&crate::intl::IntlProvider> {
        self.intl_provider.as_ref()
    }

    /// Receive bridge warnings (e.g. undeclared extra record fields) in debug builds.
    #[cfg(debug_assertions)]
    pub fn record_diagnostics(&mut self, sink: impl Fn(&str, &str) + Send + 'static) {
        self.record_diagnostics = Some(Box::new(sink));
    }

    /// Permit a fresh runtime after retirement (dead VM was already dropped on fault).
    pub fn replace_retired_runtime(&mut self) -> bool {
        self.retired.take().is_some()
    }

    /// Number of Pair C calls executed via zero-`mmap` `RealmTemplate` reset.
    pub fn template_resets(&self) -> u64 {
        self.template_resets
    }

    /// Number of calls executed via fresh `.ibc` evaluation fallback.
    pub fn fresh_fallbacks(&self) -> u64 {
        self.fresh_fallbacks
    }

    /// Number of `RealmTemplate`s captured: one per module evaluation the cache kept.
    pub fn template_captures(&self) -> u64 {
        self.template_captures
    }

    /// Whether the most recent stateless call used a cached `RealmTemplate` reset.
    pub fn last_used_template(&self) -> bool {
        self.turn_external_start.is_some()
    }

    /// Fuel spent by the most recent call.
    pub fn last_fuel_spent(&self) -> u64 {
        self.last_fuel_spent
    }

    /// Heap + external bytes charged at the end of the most recent call.
    pub fn last_charged_bytes(&self) -> usize {
        self.last_charged_bytes
    }

    #[cfg(test)]
    fn pooled_vm_has_atom(&self, key: &str) -> bool {
        self.pooled_vm
            .as_ref()
            .is_some_and(|vm| vm.roots.atoms.lookup(key).is_some())
    }

    fn turn_fuel_budget(&self) -> u64 {
        if self.config.runaway_timeout_ms == 0 {
            DEFAULT_TURN_FUEL_BUDGET
        } else {
            u64::MAX
        }
    }

    fn vm_config(&self) -> VmConfig {
        // 256 bytes per frame: the 1 MiB default keeps the VM's 4,096-frame depth.
        let max_frames = (self.config.max_stack_bytes / 256).clamp(8, 4_096);
        VmConfig {
            max_heap_bytes: self.config.memory_limit_bytes,
            max_frames,
            fuel_budget: self.turn_fuel_budget(),
            lockdown: false,
            allow_eval: !self.config.disable_eval,
            ..VmConfig::default()
        }
    }

    fn deadline(&self) -> Option<Instant> {
        if self.config.runaway_timeout_ms == 0 {
            None
        } else {
            Some(Instant::now() + Duration::from_millis(self.config.runaway_timeout_ms))
        }
    }

    fn check_engine_and_format(&self, module: &CompiledModule) -> Result<(), RuntimeFault> {
        if let Some(prior) = &self.retired {
            return Err(RuntimeFault::EngineRetired {
                prior_fault: prior.clone(),
            });
        }
        if module.format != BytecodeFormat::Ibex {
            return Err(RuntimeFault::InvalidBytecode {
                detail: format!("expected Ibex bytecode, got {:?}", module.format),
            });
        }
        Ok(())
    }

    fn apply_grant_limit(&self, mut grants: StatelessGrants) -> StatelessGrants {
        if let Some(limit) = self.config.grant_limit {
            grants.clock &= limit.clock;
            grants.crypto_random &= limit.crypto_random;
        }
        grants
    }

    fn map_vm_error(&self, err: VmError, vm: Option<&Vm>) -> RuntimeFault {
        if vm.is_some_and(|v| v.budget_exhausted()) {
            return RuntimeFault::TurnTimeout {
                timeout_ms: self.config.runaway_timeout_ms,
            };
        }
        if vm.is_some_and(|v| v.memory_exhausted()) {
            return RuntimeFault::MemoryLimitExceeded {
                limit_bytes: self.config.memory_limit_bytes,
            };
        }
        match err {
            VmError::OutOfMemory => RuntimeFault::MemoryLimitExceeded {
                limit_bytes: self.config.memory_limit_bytes,
            },
            VmError::BudgetExceeded => RuntimeFault::TurnTimeout {
                timeout_ms: self.config.runaway_timeout_ms,
            },
            VmError::Verify(detail) => RuntimeFault::InvalidBytecode { detail },
            // A value thrown out of module evaluation names its frames as a call's does.
            VmError::Thrown(text) => {
                let mut detail = one_line(&text);
                if let Some(vm) = vm {
                    push_frames(
                        &mut detail,
                        &resolved_frame_lines(
                            vm,
                            vm.inspect_thrown(vm.roots.pending_exception).vm_frames,
                        ),
                    );
                }
                RuntimeFault::runtime_error(detail)
            }
            VmError::Internal(detail) => RuntimeFault::runtime_error(detail),
        }
    }

    fn finalize_fault(&mut self, fault: RuntimeFault) -> RuntimeFault {
        if fault.retires_vm() {
            self.release_idle_vm();
            self.retired = Some(fault.to_string());
        }
        fault
    }

    /// Ensure the Pair C template cache is populated for `module`, capturing a reusable
    /// `RealmTemplate` whenever top-level module evaluation does not invoke a prelude cap.
    fn ensure_module_cache(
        &mut self,
        module: ModuleRef<'_>,
        verified: &VerifiedModule<'_>,
    ) -> Result<(), RuntimeFault> {
        if self
            .cached
            .as_ref()
            .is_some_and(|entry| module.matches(&entry.bytes))
        {
            return Ok(());
        }
        let mut init_vm = Vm::new(self.vm_config()).map_err(|e| self.map_vm_error(e, None))?;
        let init_counters = Arc::new(TurnCounters::default());
        let grants = verified.grants;
        init_vm.set_runtime_profile(self.runtime_profile);
        init_vm.host_env_mut().rng =
            Some(host::probe_rng(grants.crypto_random, init_counters.clone()));
        clock::bind(
            &mut init_vm,
            grants.clock,
            self.fixed_now_ms,
            init_counters.clone(),
        );
        let read_host = || init_counters.any();
        #[allow(unused_mut)]
        let mut prelude_slots = install_prelude_globals(
            &mut init_vm,
            std::array::from_fn(|_| host::probe_cap(init_counters.clone())),
            grants,
        )
        .map_err(|e| self.map_vm_error(e, Some(&init_vm)))?;
        if self.web_events {
            crate::web_events::install_web_events(&mut init_vm)
                .map_err(|e| self.map_vm_error(e, Some(&init_vm)))?;
        }
        #[cfg(feature = "intl")]
        if self.intl_provider.is_some() {
            let intl_slots = crate::intl::install_intl_globals(
                &mut init_vm,
                crate::intl::IntlMode::Probe(init_counters.clone()),
            )
            .map_err(|e| self.map_vm_error(e, Some(&init_vm)))?;
            prelude_slots.extend(intl_slots);
        }
        let turn_slot = if self.turn_host.is_some() {
            let slot =
                turn_host::install(&mut init_vm, crate::host::probe_cap(init_counters.clone()))
                    .map_err(|e| self.map_vm_error(e, Some(&init_vm)))?;
            Some(slot)
        } else {
            None
        };
        if self.config.freeze_intrinsics {
            init_vm.lockdown_intrinsics();
        }
        init_vm.set_deadline(self.deadline());
        let init_res = init_vm.run_module(verified.ibc.to_vec());
        let is_containment = |err: &VmError, vm: &Vm| {
            matches!(err, VmError::OutOfMemory | VmError::BudgetExceeded)
                || vm.budget_exhausted()
                || vm.memory_exhausted()
        };
        match init_res {
            Ok(exports_val) => {
                let micro_res = init_vm.drain_microtasks();
                if let Err(ref err) = micro_res {
                    if is_containment(err, &init_vm) {
                        let fault = self.map_vm_error(err.clone(), Some(&init_vm));
                        return Err(self.finalize_fault(fault));
                    }
                }
                if read_host() || micro_res.is_err() {
                    self.cached = Some(CachedEntry {
                        bytes: module.cache_key(),
                        grants,
                        module: CachedModule::FreshEval,
                    });
                    return Ok(());
                }
                init_vm.set_deadline(None);
                init_vm.host_env_mut().rng = None;
                clock::bind(&mut init_vm, false, None, init_counters);
                // Only a turn-host engine copies its slots to add the turn host's.
                let captured = match turn_slot {
                    Some(slot) => {
                        let all_slots: Vec<CapSlot> =
                            prelude_slots.iter().copied().chain([slot]).collect();
                        init_vm.capture_realm_template_with_prelude_caps(exports_val, &all_slots)
                    }
                    None => init_vm
                        .capture_realm_template_with_prelude_caps(exports_val, &prelude_slots),
                };
                let cached_mod = match captured {
                    Ok(template) => {
                        let template_ext_len = init_vm.heap.externals_ref().len();
                        self.template_captures += 1;
                        // Retain `init_vm` as the pooled shell so cold start allocates one VM
                        // and the first template reset immediately hits the `same_tmpl` fast path.
                        self.pooled_vm = Some(init_vm);
                        self.pooled_env_key = None;
                        CachedModule::Template {
                            template,
                            prelude_slots,
                            turn_slot,
                            template_ext_len,
                        }
                    }
                    Err(_) => CachedModule::FreshEval,
                };
                self.cached = Some(CachedEntry {
                    bytes: module.cache_key(),
                    grants,
                    module: cached_mod,
                });
                Ok(())
            }
            Err(err) if is_containment(&err, &init_vm) => {
                let fault = self.map_vm_error(err, Some(&init_vm));
                Err(self.finalize_fault(fault))
            }
            Err(VmError::Thrown(_)) if read_host() => {
                self.cached = Some(CachedEntry {
                    bytes: module.cache_key(),
                    grants,
                    module: CachedModule::FreshEval,
                });
                Ok(())
            }
            Err(err) => {
                let fault = self.map_vm_error(err, Some(&init_vm));
                Err(self.finalize_fault(fault))
            }
        }
    }

    /// Bind the turn's grants before running any module code or reusing its template.
    fn prepare_turn_vm(
        &mut self,
        module: ModuleRef<'_>,
        host_state: Rc<RefCell<CallHostState>>,
        custom_rng: bool,
    ) -> Result<JsValue, RuntimeFault> {
        let artifact = module.module();
        self.check_engine_and_format(artifact)?;
        let cached_template_grants = if self.install_policy.is_none() {
            self.cached
                .as_ref()
                .filter(|entry| {
                    matches!(entry.module, CachedModule::Template { .. })
                        && module.matches(&entry.bytes)
                })
                .map(|entry| self.apply_grant_limit(entry.grants))
        } else {
            None
        };
        let (grants, verified_ibc) = if let Some(grants) = cached_template_grants {
            (grants, None)
        } else {
            let mut verified = verified_module(&artifact.bytes)?;
            verified.grants = self.apply_grant_limit(verified.grants);
            if self.install_policy.is_none() {
                self.ensure_module_cache(module, &verified)?;
            }
            (verified.grants, Some(verified.ibc))
        };
        let fixed = self.fixed_now_ms;
        let callbacks = prelude_callbacks(host_state.clone(), grants, move || fixed);
        if let Some(CachedModule::Template {
            template,
            prelude_slots,
            turn_slot,
            template_ext_len,
        }) = self.cached.as_ref().map(|e| &e.module)
        {
            if self.pooled_vm.is_none() {
                let mut shell =
                    Vm::new(self.vm_config()).map_err(|e| self.map_vm_error(e, None))?;
                if self.web_events {
                    crate::web_events::register_dispatcher(&mut shell);
                }
                shell.print_sink = Some(Box::new(|_| {}));
                self.pooled_vm = Some(shell);
                self.pooled_env_key = None;
            }
            let deadline = self.deadline();
            let turn_fuel = self.turn_fuel_budget();
            #[cfg(test)]
            let turn_fuel = self.turn_fuel_override.unwrap_or(turn_fuel);
            let mut caps =
                Vec::with_capacity(prelude_slots.len() + usize::from(turn_slot.is_some()));
            caps.extend(
                prelude_slots[..PRELUDE_CAP_COUNT]
                    .iter()
                    .copied()
                    .zip(callbacks),
            );
            #[cfg(feature = "intl")]
            if let Some(ref provider) = self.intl_provider {
                if prelude_slots.len() > PRELUDE_CAP_COUNT {
                    crate::intl::push_intl_callbacks(
                        provider,
                        &prelude_slots[PRELUDE_CAP_COUNT..],
                        &mut caps,
                    );
                }
            }
            if let (Some(slot), Some(binding)) = (*turn_slot, &self.turn_host) {
                caps.push((slot, binding.cap()));
            }
            let reset_res = self
                .pooled_vm
                .as_mut()
                .unwrap()
                .reset_from_template_with_caps(template, caps);
            let exports = match reset_res {
                Ok(v) => v,
                Err(e) => {
                    let fault = self.map_vm_error(e, self.pooled_vm.as_ref());
                    self.release_idle_vm();
                    return Err(self.finalize_fault(fault));
                }
            };
            let vm_mut = self.pooled_vm.as_mut().unwrap();
            vm_mut.set_fuel_budget(turn_fuel);
            vm_mut.set_deadline(deadline);
            if custom_rng || self.pooled_env_key != Some(grants) {
                if vm_mut.print_sink.is_none() {
                    vm_mut.print_sink = Some(Box::new(|_| {}));
                }
                clock::bind(
                    vm_mut,
                    grants.clock,
                    self.fixed_now_ms,
                    self.counters.clone(),
                );
                vm_mut.host_env_mut().rng =
                    Some(host_state.borrow().host_rng(grants.crypto_random));
                vm_mut.set_runtime_profile(self.runtime_profile);
                self.pooled_env_key = if custom_rng { None } else { Some(grants) };
            }
            self.template_resets += 1;
            self.turn_external_start = Some(*template_ext_len);
            return Ok(exports);
        }

        // Fresh-evaluation fallback (also handles modules whose top-level invokes host caps).
        let ibc_bytes = verified_ibc.expect("only template hits skip verification");
        self.evaluate_fresh(ibc_bytes, grants, host_state, callbacks)
    }

    fn evaluate_fresh(
        &mut self,
        ibc_bytes: &[u8],
        grants: StatelessGrants,
        host_state: Rc<RefCell<CallHostState>>,
        callbacks: [ibex_vm::cap_table::CapCallback; PRELUDE_CAP_COUNT],
    ) -> Result<JsValue, RuntimeFault> {
        let turn_rng = host_state.borrow().host_rng(grants.crypto_random);
        let mut vm = Vm::new(self.vm_config()).map_err(|e| self.map_vm_error(e, None))?;
        vm.set_runtime_profile(self.runtime_profile);
        vm.host_env_mut().rng = Some(turn_rng);
        clock::bind(
            &mut vm,
            grants.clock,
            self.fixed_now_ms,
            self.counters.clone(),
        );
        let _slots = install_prelude_globals(&mut vm, callbacks, grants)
            .map_err(|e| self.map_vm_error(e, Some(&vm)))?;
        if self.web_events {
            crate::web_events::install_web_events(&mut vm)
                .map_err(|e| self.map_vm_error(e, Some(&vm)))?;
        }
        #[cfg(feature = "intl")]
        if let Some(ref provider) = self.intl_provider {
            crate::intl::install_intl_globals(&mut vm, crate::intl::IntlMode::Live(provider))
                .map_err(|e| self.map_vm_error(e, Some(&vm)))?;
        }
        if let Some(binding) = &self.turn_host {
            turn_host::install(&mut vm, binding.cap())
                .map_err(|e| self.map_vm_error(e, Some(&vm)))?;
        }
        if let Some(install) = &self.install_policy {
            install(&mut vm);
        } else if self.config.freeze_intrinsics {
            vm.lockdown_intrinsics();
        }
        vm.set_deadline(self.deadline());
        let exports = match vm.run_module(ibc_bytes.to_vec()) {
            Ok(v) => v,
            Err(e) => {
                let fault = self.map_vm_error(e, Some(&vm));
                return Err(self.finalize_fault(fault));
            }
        };
        if let Err(e) = vm.drain_microtasks() {
            let fault = self.map_vm_error(e, Some(&vm));
            return Err(self.finalize_fault(fault));
        }
        self.pooled_vm = Some(vm);
        self.pooled_env_key = None;
        self.fresh_fallbacks += 1;
        self.turn_external_start = None;
        Ok(exports)
    }

    fn classify_exc(&mut self, facts: ExcFacts) -> RuntimeFault {
        let fault = exc_fault(&self.config, facts);
        self.finalize_fault(fault)
    }

    /// Verify that `module` evaluates cleanly and exposes every required callable export name.
    pub fn verify_callable_exports(
        &mut self,
        module: &CompiledModule,
        names: &[String],
    ) -> Result<(), RuntimeFault> {
        self.counters.reset();
        self.host_state.borrow_mut().reset_for_turn();
        let host_state = self.host_state.clone();
        let exports_initial =
            self.prepare_turn_vm(ModuleRef::Borrowed(module), host_state, false)?;
        let result = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let r_exp = vm.push_root(exports_initial);
            let mut check = Ok(());
            for name in names {
                let atom = vm.roots.atoms.intern(name);
                let exports_live = vm.root_at(r_exp);
                match get_prop_result(vm, exports_live, atom, None) {
                    Ok(callee) if is_callable(vm, callee) => {}
                    Ok(_) => {
                        check = Err(Ok(RuntimeFault::UnknownExport { name: name.clone() }));
                        break;
                    }
                    Err(exc) => {
                        check = Err(Err(exc_facts(vm, exc)));
                        break;
                    }
                }
            }
            vm.pop_roots(r_exp);
            check
        };
        self.finish_turn();
        match result {
            Ok(()) => Ok(()),
            Err(Ok(fault)) => Err(self.finalize_fault(fault)),
            Err(Err(facts)) => Err(self.classify_exc(facts)),
        }
    }

    /// Execute one stateless call with separate handling of declared shape refusals.
    pub fn call_with_shape_refusal(
        &mut self,
        module: &CompiledModule,
        export: &str,
        args: &[PlanValue],
        signature: Option<&CallSignature>,
        refuse_shape: impl FnOnce(String) -> Result<Vec<u8>, RuntimeFault>,
    ) -> Result<CallOutcome, RuntimeFault> {
        self.exec_rooted(
            ModuleRef::Borrowed(module),
            export,
            ArgsInput::Values(args),
            signature,
            refuse_shape,
            None,
            None,
        )
    }

    /// Execute one stateless call directly from canonical `exact_plan::Value` bytes with
    /// separate handling of declared shape refusals.
    pub fn call_bytes_with_shape_refusal(
        &mut self,
        module: &CompiledModule,
        export: &str,
        args_bytes: &[u8],
        signature: Option<&CallSignature>,
        refuse_shape: impl FnOnce(String) -> Result<Vec<u8>, RuntimeFault>,
    ) -> Result<CallOutcome, RuntimeFault> {
        self.exec_rooted(
            ModuleRef::Borrowed(module),
            export,
            ArgsInput::Bytes(args_bytes),
            signature,
            refuse_shape,
            None,
            None,
        )
    }

    /// Execute one stateless call whose guest reaches `turn.host` through
    /// `__exact_turn_host`, calling `turn.pump` after each microtask drain while the
    /// returned promise is pending. The engine must be opened [`IbexEngine::with_turn_host`].
    pub fn call_with_turn_host(
        &mut self,
        module: &CompiledModule,
        export: &str,
        args: &[PlanValue],
        signature: Option<&CallSignature>,
        turn: &TurnCall,
    ) -> Result<CallOutcome, RuntimeFault> {
        let Some(binding) = &self.turn_host else {
            return Err(RuntimeFault::BadArguments {
                detail: "open the engine with_turn_host before calling with a turn host".into(),
            });
        };
        // Held until this function returns, by any path: an idle engine holds no host.
        let _bound = binding.bind(turn.host.clone());
        self.exec_rooted(
            ModuleRef::Borrowed(module),
            export,
            ArgsInput::Values(args),
            signature,
            |detail| Err(reply_fault(detail)),
            Some(turn),
            None,
        )
    }

    fn exec_rooted(
        &mut self,
        module: ModuleRef<'_>,
        export: &str,
        args_source: ArgsInput<'_>,
        signature: Option<&CallSignature>,
        refuse_shape: impl FnOnce(String) -> Result<Vec<u8>, RuntimeFault>,
        turn: Option<&TurnCall>,
        target: Option<&str>,
    ) -> Result<CallOutcome, RuntimeFault> {
        if let ArgsInput::Bytes(bytes) = args_source {
            wire::validate_plan_list_bytes(bytes)?;
        }
        self.last_pumps = 0;
        self.counters.reset();
        let custom_seed = turn.and_then(|turn| turn.entropy_seed);
        let host_state = match custom_seed {
            Some(seed) => Rc::new(RefCell::new(CallHostState::new(
                Arc::new(Mutex::new(SessionCrypto::call_stream(seed))),
                self.counters.clone(),
            ))),
            None => {
                self.host_state.borrow_mut().reset_for_turn();
                self.host_state.clone()
            }
        };
        let exports = self.prepare_turn_vm(module, host_state.clone(), custom_seed.is_some())?;
        let gate = self.http_gate(target, export);
        let reply = self.invoke(exports, export, args_source, signature, refuse_shape, turn);
        drop(gate);
        self.finish_turn();
        Ok(self.outcome(reply?, &host_state))
    }

    fn outcome(&self, value_bytes: Vec<u8>, host_state: &RefCell<CallHostState>) -> CallOutcome {
        let console_lines = std::mem::take(&mut host_state.borrow_mut().console_lines);
        CallOutcome {
            value_bytes,
            entropy_draws: self.counters.entropy_draws.load(Ordering::Relaxed),
            clock_reads: self.counters.clock_reads.load(Ordering::Relaxed),
            console_lines,
            engine_crossings: 1,
        }
    }

    fn invoke(
        &mut self,
        exports_initial: JsValue,
        export: &str,
        args_source: ArgsInput<'_>,
        signature: Option<&CallSignature>,
        refuse_shape: impl FnOnce(String) -> Result<Vec<u8>, RuntimeFault>,
        turn: Option<&TurnCall>,
    ) -> Result<Vec<u8>, RuntimeFault> {
        let arg_shapes = signature.map(|s| s.args.as_slice());
        let ret_shape = signature.and_then(|s| s.result.as_ref());

        // Root `exports` across argument encoding AND export lookup so moving GC never
        // invalidates `exports` or any encoded argument cell.
        let (r_exp, args) = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let r_exp = vm.push_root(exports_initial);
            let encoded = match args_source {
                ArgsInput::Values(vals) => encode_plan_args_to_vm(vm, vals, arg_shapes),
                ArgsInput::Bytes(bytes) | ArgsInput::ValidatedBytes(bytes) => {
                    decode_plan_bytes_args_to_vm(vm, bytes, arg_shapes)
                }
            };
            match encoded {
                Ok(args) => (r_exp, args),
                Err(fault) => {
                    vm.pop_roots(r_exp);
                    return Err(self.finalize_fault(fault));
                }
            }
        };

        let call_outcome = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let atom = vm.roots.atoms.intern(export);
            let exports_live = vm.root_at(r_exp);
            let callee = match get_prop_result(vm, exports_live, atom, None) {
                Ok(v) => v,
                Err(exc) => {
                    let facts = exc_facts(vm, exc);
                    vm.pop_roots(r_exp);
                    return Err(self.classify_exc(facts));
                }
            };
            if !is_callable(vm, callee) {
                vm.pop_roots(r_exp);
                return Err(RuntimeFault::UnknownExport {
                    name: export.to_string(),
                });
            }
            let r_callee = vm.push_root(callee);
            let callee_live = vm.root_at(r_callee);
            let res = call_with_rooted_args(vm, callee_live, args);
            let res = match (res, turn) {
                (Ok(value), Some(turn)) => {
                    let r_ret = vm.push_root(value);
                    let (pumped, pumps) = turn_host::pump_turns(vm, r_exp, r_ret, &turn.pump);
                    self.last_pumps = pumps;
                    pumped
                }
                (res, _) => res.map_err(PumpStop::Thrown),
            };
            vm.pop_roots(r_exp);
            res
        };

        let call_outcome = match call_outcome {
            // A queued job's throw leaves its exception pending: classify the thrown value.
            Err(PumpStop::Vm(VmError::Thrown(_))) => Err(PumpStop::Thrown(
                self.pooled_vm.as_ref().unwrap().roots.pending_exception,
            )),
            other => other,
        };
        let ret_val = match call_outcome {
            Ok(v) => v,
            Err(PumpStop::Thrown(exc)) => {
                let facts = exc_facts(self.pooled_vm.as_mut().unwrap(), exc);
                return Err(self.classify_exc(facts));
            }
            Err(PumpStop::Vm(err)) => {
                let fault = self.map_vm_error(err, self.pooled_vm.as_ref());
                return Err(self.finalize_fault(fault));
            }
        };

        let settled = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let r_ret = vm.push_root(ret_val);
            let drain_res = vm.drain_microtasks();
            let timed = vm.budget_exhausted();
            let oom = vm.memory_exhausted();
            let ret_live = vm.root_at(r_ret);
            vm.pop_roots(r_ret);
            // A drain that returns normally may still have spent the turn's budget or memory.
            match drain_res {
                _ if timed || oom => Err(exc_fault(&self.config, ExcFacts::contained(timed, oom))),
                Ok(()) => unwrap_promise(vm, ret_live, export, &self.config),
                Err(VmError::Thrown(_)) => {
                    let exc = vm.roots.pending_exception;
                    let facts = exc_facts(vm, exc);
                    Err(exc_fault(&self.config, facts))
                }
                Err(err) => Err(self.map_vm_error(err, None)),
            }
        };
        let settled = settled.map_err(|fault| self.finalize_fault(fault))?;

        #[cfg(debug_assertions)]
        let mut diagnostic = self.record_diagnostics.as_ref().map(|_| String::new());

        let reply_res = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let r = encode_js_reply_to_plan_bytes(
                vm,
                settled,
                ret_shape,
                self.config.memory_limit_bytes,
                #[cfg(debug_assertions)]
                diagnostic.as_mut(),
            );
            self.last_fuel_spent = vm.fuel_spent();
            self.last_charged_bytes = vm.heap.charged_bytes();
            r
        };

        let value_bytes = match reply_res {
            Ok(bytes) => bytes,
            Err(ReplyDecodeErr::Shape(why)) => refuse_shape(why.to_string())?,
            Err(ReplyDecodeErr::Fault(fault)) => {
                let fault = match fault {
                    RuntimeFault::TurnTimeout { .. } => RuntimeFault::TurnTimeout {
                        timeout_ms: self.config.runaway_timeout_ms,
                    },
                    other => other,
                };
                return Err(self.finalize_fault(fault));
            }
        };

        #[cfg(debug_assertions)]
        if let (Some(sink), Some(msg)) = (
            &self.record_diagnostics,
            diagnostic.filter(|m| !m.is_empty()),
        ) {
            sink(export, &msg);
        }

        Ok(value_bytes)
    }

    /// Execute `export` with a borrowed `ArrayBuffer` (`BufferOwnership::DetachedOnReturn`)
    /// deterministically detached via [`DetachedBufferScope`] before returning, optionally
    /// invoking `post_export` in the same realm to prove any retained view observes
    /// `byteLength === 0` (`LLP 1198` D3).
    pub fn call_with_detached_buffer(
        &mut self,
        module: &CompiledModule,
        export: &str,
        post_export: Option<&str>,
        payload: &[u8],
    ) -> Result<PlanValue, RuntimeFault> {
        self.counters.reset();
        self.host_state.borrow_mut().reset_for_turn();
        let host_state = self.host_state.clone();
        let exports = self.prepare_turn_vm(ModuleRef::Borrowed(module), host_state, false)?;
        let reply = self.invoke_detached(exports, export, post_export, payload);
        self.finish_turn();
        reply
    }

    fn invoke_detached(
        &mut self,
        exports: JsValue,
        export: &str,
        post_export: Option<&str>,
        payload: &[u8],
    ) -> Result<PlanValue, RuntimeFault> {
        let r_exp = self.pooled_vm.as_mut().unwrap().push_root(exports);

        // Allocate borrowed ArrayBuffer inside DetachedBufferScope so it detaches on scope exit.
        enum FirstErr {
            Fault(RuntimeFault),
            Exc(ExcFacts),
        }
        let limit_bytes = self.config.memory_limit_bytes;
        let first_res: Result<JsValue, FirstErr> = {
            let vm = self.pooled_vm.as_mut().unwrap();
            let mut scope = DetachedBufferScope::new(vm);
            match scope.alloc_array_buffer(payload, BufferOwnership::DetachedOnReturn) {
                Err(_) => Err(FirstErr::Fault(RuntimeFault::MemoryLimitExceeded {
                    limit_bytes,
                })),
                Ok(ab_val) => {
                    let vm = scope.vm();
                    let r_ab = vm.push_root(ab_val);
                    let atom = vm.roots.atoms.intern(export);
                    let exp_live = vm.root_at(r_exp);
                    let res = match get_prop_result(vm, exp_live, atom, None) {
                        Err(exc) => Err(FirstErr::Exc(exc_facts(vm, exc))),
                        Ok(callee) if !is_callable(vm, callee) => {
                            Err(FirstErr::Fault(RuntimeFault::UnknownExport {
                                name: export.to_string(),
                            }))
                        }
                        Ok(callee) => {
                            let r_callee = vm.push_root(callee);
                            let ab_live = vm.root_at(r_ab);
                            let callee_live = vm.root_at(r_callee);
                            vm.call_value(callee_live, JsValue::UNDEFINED, &[ab_live])
                                .map_err(|exc| FirstErr::Exc(exc_facts(vm, exc)))
                        }
                    };
                    vm.pop_roots(r_ab);
                    res
                }
            }
            // `scope` drops here -> detaches `ab_val` deterministically!
        };

        let first_val = match first_res {
            Ok(v) => v,
            Err(FirstErr::Fault(fault)) => {
                self.pooled_vm.as_mut().unwrap().pop_roots(r_exp);
                return Err(self.finalize_fault(fault));
            }
            Err(FirstErr::Exc(facts)) => {
                self.pooled_vm.as_mut().unwrap().pop_roots(r_exp);
                return Err(self.classify_exc(facts));
            }
        };

        let final_val = if let Some(post) = post_export {
            let vm = self.pooled_vm.as_mut().unwrap();
            let atom = vm.roots.atoms.intern(post);
            let exp_live = vm.root_at(r_exp);
            let callee = match get_prop_result(vm, exp_live, atom, None) {
                Ok(v) => v,
                Err(exc) => {
                    let facts = exc_facts(vm, exc);
                    vm.pop_roots(r_exp);
                    return Err(self.classify_exc(facts));
                }
            };
            if !is_callable(vm, callee) {
                vm.pop_roots(r_exp);
                return Err(RuntimeFault::UnknownExport {
                    name: post.to_string(),
                });
            }
            match vm.call_value(callee, JsValue::UNDEFINED, &[]) {
                Ok(v) => v,
                Err(exc) => {
                    let facts = exc_facts(vm, exc);
                    vm.pop_roots(r_exp);
                    return Err(self.classify_exc(facts));
                }
            }
        } else {
            first_val
        };

        let bytes_res = {
            let vm = self.pooled_vm.as_mut().unwrap();
            vm.pop_roots(r_exp);
            encode_js_reply_to_plan_bytes(
                vm,
                final_val,
                None,
                self.config.memory_limit_bytes,
                #[cfg(debug_assertions)]
                None,
            )
        };
        let bytes = match bytes_res {
            Ok(b) => b,
            Err(ReplyDecodeErr::Shape(d)) => return Err(reply_fault(d.to_string())),
            Err(ReplyDecodeErr::Fault(f)) => {
                let f = match f {
                    RuntimeFault::TurnTimeout { .. } => RuntimeFault::TurnTimeout {
                        timeout_ms: self.config.runaway_timeout_ms,
                    },
                    other => other,
                };
                return Err(self.finalize_fault(f));
            }
        };
        PlanValue::from_bytes(&bytes).map_err(|e| {
            RuntimeFault::runtime_error(format!("decode detached buffer reply: {e:?}"))
        })
    }

    /// Exercise carrier-supplied external `ArrayBuffer` allocations against `memory_limit_bytes`
    /// to prove cumulative external-memory containment covers host-imported buffers too.
    pub fn test_carrier_buffer_oom(
        &mut self,
        count: usize,
        chunk_bytes: usize,
    ) -> Result<(), RuntimeFault> {
        if let Some(prior) = &self.retired {
            return Err(RuntimeFault::EngineRetired {
                prior_fault: prior.clone(),
            });
        }
        let mut vm = Vm::new(self.vm_config()).map_err(|e| self.map_vm_error(e, None))?;
        let chunk = vec![0u8; chunk_bytes];
        let mut pinned = Vec::with_capacity(count);
        for _ in 0..count {
            match ibex_seam::direct::alloc_array_buffer_from_bytes(&mut vm, &chunk) {
                Ok(ab) => {
                    pinned.push(vm.push_root(ab));
                }
                Err(_) => {
                    let fault = RuntimeFault::MemoryLimitExceeded {
                        limit_bytes: self.config.memory_limit_bytes,
                    };
                    return Err(self.finalize_fault(fault));
                }
            }
        }
        Ok(())
    }
}

// Export lookup can run guest code and move the arguments. Read them from
// their roots only when the callee is ready.
fn call_with_rooted_args(
    vm: &mut Vm,
    callee: JsValue,
    roots: std::ops::Range<usize>,
) -> Result<JsValue, JsValue> {
    let mut stack = [JsValue::UNDEFINED; 8];
    let mut heap = Vec::new();
    let args = if roots.len() <= stack.len() {
        let args = &mut stack[..roots.len()];
        for (slot, root) in args.iter_mut().zip(roots) {
            *slot = vm.root_at(root);
        }
        args
    } else {
        heap.extend(roots.map(|root| vm.root_at(root)));
        heap.as_mut_slice()
    };
    vm.call_value(callee, JsValue::UNDEFINED, args)
}

pub(crate) enum ArgsInput<'a> {
    Values(&'a [PlanValue]),
    Bytes(&'a [u8]),
    ValidatedBytes(&'a [u8]),
}

pub(crate) fn is_callable(vm: &Vm, val: JsValue) -> bool {
    let Some(ptr) = val.as_ptr() else {
        return false;
    };
    let hdr = unsafe { *(vm.heap.ptr_to_raw(ptr) as *const CellHeader) };
    matches!(
        hdr.kind(),
        Some(CellKind::Closure | CellKind::NativeFn | CellKind::Proxy)
    )
}

impl JsEngine for IbexEngine {
    fn format(&self) -> BytecodeFormat {
        BytecodeFormat::Ibex
    }

    fn config(&self) -> &EngineConfig {
        &self.config
    }

    fn compile_module(
        &self,
        _module_name: &str,
        _source: &str,
    ) -> Result<CompiledModule, RuntimeFault> {
        Err(RuntimeFault::InvalidBytecode {
            detail: "runtime IbexEngine executes precompiled .ibc bytecode; compile with exact-js-ibex-compile"
                .into(),
        })
    }

    fn call_stateless(
        &mut self,
        module: &CompiledModule,
        export: &str,
        args: &[PlanValue],
        signature: Option<&CallSignature>,
    ) -> Result<CallOutcome, RuntimeFault> {
        self.call_with_shape_refusal(module, export, args, signature, |detail| {
            Err(reply_fault(detail))
        })
    }

    fn call_stateless_bytes(
        &mut self,
        module: &CompiledModule,
        export: &str,
        args_bytes: &[u8],
        signature: Option<&CallSignature>,
    ) -> Result<CallOutcome, RuntimeFault> {
        self.call_bytes_with_shape_refusal(module, export, args_bytes, signature, |detail| {
            Err(reply_fault(detail))
        })
    }

    fn is_retired(&self) -> bool {
        self.retired.is_some()
    }

    fn live_vm_count(&self) -> usize {
        usize::from(self.pooled_vm.is_some())
    }
}

#[cfg(test)]
mod tests;

exact_plan::link_ibex_url! { pub mod links; }
