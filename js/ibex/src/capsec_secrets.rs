//! The `exact:secrets` carrier (LLP 1172.009.000 D1–D3): `read`, `write` and `remove` on the
//! names the module's `secret.keep` lines declare, over a host [`SecretStore`].
//!
//! - A read runs only while an export runs, never while the module evaluates.
//! - A write or removal runs only in the one-shot `send` that the HTTP gate also opens.
//! - A write or removal of a name the call read or wrote fails with `ECHANGED` when another
//!   writer changed the item since.
//! - In a session actor all three run in every turn once the module has loaded, and what the
//!   instance read or wrote takes the place of what the call did.
//! - Every call settles a promise. A failure carries a code and never a value.
//!
//! An engine reaches this module only through the [`Bind`] that `with_secret_store` makes, so
//! a host that never calls it links neither this carrier nor the disclosure check (P9). It
//! keeps only the check that refuses a module with `secret.keep` lines.

use crate::capsec::{carrier_error_js, js_str, wrap_frozen_binding};
use crate::capsec_disclosure::Disclosure;
use exact_js_api::RuntimeFault;
use exact_service_authority::{CapSecSession, DenialReason, DenialRecord};
use exact_service_http::CarrierError;
use ibex_value::Value as JsValue;
use ibex_vm::promise::{alloc_promise, settle_promise, PROMISE_FULFILLED, PROMISE_REJECTED};
use ibex_vm::Vm;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The largest value a call can write, in UTF-8 bytes (D1).
pub const MAX_SECRET_BYTES: usize = 64 * 1024;

/// A host store for kept secrets. A failure is the store's typed cause, never a value.
pub trait SecretStore: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<String>, String>;

    /// Write `value`, or remove the item for `None`. With `seen`, change the item only while
    /// it still holds what the call last read or wrote: `Ok(false)` leaves it as another
    /// writer left it.
    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String>;

    /// Keep `name` behind the presence policy that `words`, the rest of its `secret.keep`
    /// line, ask for. `true` means the store applies it: each operation then needs an unlock
    /// from a person's action, and fails with a cause starting `secret EPRESENCE` without one.
    /// A store that answers `false` leaves the name refused with `PresenceRequired`.
    fn protect(&self, name: &str, words: &str) -> bool {
        let _ = (name, words);
        false
    }
}

/// Mints the `exact:secrets` namespace for a package.
pub(crate) type Mint = Arc<dyn Fn(&mut Vm, &str) -> Result<JsValue, JsValue> + Send + Sync>;

/// Opens the secrets of one engine, whose writes run only while the flag is set. Calls that
/// wait at the same time each have an engine, so none sees what another read.
pub(crate) type Bind =
    Arc<dyn Fn(&CapSecSession, &[String], Arc<AtomicBool>) -> (Mint, Arc<dyn Watch>) + Send + Sync>;

/// What an engine tells its secrets about the call that runs.
pub(crate) trait Watch: Send + Sync {
    /// Forget what an earlier call read or wrote.
    fn begin(&self);

    /// Admit operations while an export runs. Module evaluation finds the gate shut.
    fn set_open(&self, open: bool);

    /// Why the call's outcome, its answer and console lines or its fault, must not be
    /// delivered.
    fn refuse(&self, outcome: Result<(&[u8], &[String]), &RuntimeFault>) -> Option<RuntimeFault>;
}

/// The secrets a module reaches in `store`.
pub(crate) fn bind(store: Arc<dyn SecretStore>) -> Bind {
    Arc::new(move |session, lines, armed| {
        let call = Arc::<SecretCall>::default();
        let store = store.clone();
        let carrier = ExactSecretCarrier::new(session.clone(), store, lines, call.clone(), armed);
        let carrier = Arc::new(carrier);
        let mint: Mint = Arc::new(move |vm, principal| mint_binding(vm, &carrier, principal));
        (mint, call)
    })
}

#[derive(Default)]
struct SecretCall {
    open: AtomicBool,
    /// Each name this call read or wrote and what the item held then.
    seen: Mutex<BTreeMap<String, Option<String>>>,
    /// The strings this call read or wrote, which its outcome must not hold.
    disclosed: Disclosure,
}

impl Watch for SecretCall {
    fn begin(&self) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.disclosed.clear();
    }

    fn set_open(&self, open: bool) {
        self.open.store(open, Ordering::Release);
    }

    fn refuse(&self, outcome: Result<(&[u8], &[String]), &RuntimeFault>) -> Option<RuntimeFault> {
        self.disclosed.refuse(outcome)
    }
}

/// A declared name, and whether its grant asks for a presence policy that the store does not
/// apply.
struct Declared {
    unapplied: bool,
}

/// The `exact:secrets` carrier for one engine.
struct ExactSecretCarrier {
    session: CapSecSession,
    store: Arc<dyn SecretStore>,
    names: BTreeMap<String, Declared>,
    call: Arc<SecretCall>,
    armed: Arc<AtomicBool>,
}

/// A failure the carrier reports to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SecretFailure {
    Carrier(CarrierError),
    /// A rejection with `code`: `SecretUnavailable`, `TooLarge`, `PresenceRequired` or
    /// `ECHANGED`.
    Coded(&'static str, String),
}

impl ExactSecretCarrier {
    /// A carrier for the names in `lines`, each `secret.keep <name>` with an optional policy.
    fn new(
        session: CapSecSession,
        store: Arc<dyn SecretStore>,
        lines: &[String],
        call: Arc<SecretCall>,
        armed: Arc<AtomicBool>,
    ) -> Self {
        let mut names = BTreeMap::new();
        for line in lines {
            let mut words = line.split_whitespace();
            if words.next() != Some("secret.keep") {
                continue;
            }
            if let Some(name) = words.next() {
                let words = words.collect::<Vec<_>>().join(" ");
                let unapplied = !words.is_empty() && !store.protect(name, &words);
                names.insert(name.to_owned(), Declared { unapplied });
            }
        }
        Self {
            session,
            store,
            names,
            call,
            armed,
        }
    }

    fn deny(&self, principal: &str, summary: String) -> SecretFailure {
        let denial = DenialRecord {
            turn_id: self.session.turn_id(),
            principal: principal.to_string(),
            cap: "secret.keep".into(),
            operation_summary: summary,
            reason: DenialReason::OutsideGrant,
            untrusted: true,
            suggested_minimal_grant: None,
        };
        self.session.emit_denial(&denial);
        SecretFailure::Carrier(CarrierError::Denied(denial))
    }

    fn admit(&self, principal: &str, name: &str) -> Result<(), SecretFailure> {
        let Some(declared) = self.names.get(name) else {
            return Err(self.deny(principal, format!("`{name}` has no secret.keep grant")));
        };
        if !self.call.open.load(Ordering::Acquire) {
            return Err(self.deny(
                principal,
                "kept secrets are read in a resource, send or local call, not while the \
                 module loads"
                    .into(),
            ));
        }
        if declared.unapplied {
            return Err(SecretFailure::Coded(
                "PresenceRequired",
                format!(
                    "`{name}` needs a person's action and a prompt, which this host cannot show"
                ),
            ));
        }
        Ok(())
    }

    fn read(&self, principal: &str, name: &str) -> Result<Option<String>, SecretFailure> {
        self.admit(principal, name)?;
        let value = self.store.read(name).map_err(unavailable)?;
        if let Some(value) = &value {
            self.call.disclosed.record(name, value);
        }
        let mut seen = self.call.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.insert(name.to_owned(), value.clone());
        Ok(value)
    }

    /// Write `value`, or remove the item for `None`. A denied call says so whatever its value
    /// is, and records nothing.
    fn write(&self, principal: &str, name: &str, value: Option<&str>) -> Result<(), SecretFailure> {
        self.admit(principal, name)?;
        if !self.armed.load(Ordering::Acquire) {
            return Err(self.deny(
                principal,
                "kept secrets change only in the send of an action".into(),
            ));
        }
        if let Some(value) = value {
            if value.len() > MAX_SECRET_BYTES {
                return Err(SecretFailure::Coded(
                    "TooLarge",
                    format!(
                        "`{name}` takes at most {MAX_SECRET_BYTES} UTF-8 bytes, not {}",
                        value.len()
                    ),
                ));
            }
            self.call.disclosed.record(name, value);
        }
        let mut seen = self.call.seen.lock().unwrap_or_else(|e| e.into_inner());
        let read = seen.get(name).map(Option::as_deref);
        if !self.store.write(name, read, value).map_err(unavailable)? {
            return Err(SecretFailure::Coded(
                "ECHANGED",
                format!("another writer changed `{name}` after this call read or wrote it"),
            ));
        }
        seen.insert(name.to_owned(), value.map(str::to_owned));
        Ok(())
    }
}

/// The failure of a store call: `PresenceRequired` when a protected name had no unlock that
/// its policy accepts, `SecretUnavailable` otherwise.
fn unavailable(cause: String) -> SecretFailure {
    if cause.starts_with("secret EPRESENCE") {
        return SecretFailure::Coded("PresenceRequired", cause);
    }
    SecretFailure::Coded("SecretUnavailable", cause)
}

impl SecretFailure {
    fn into_js_error(self, vm: &mut Vm) -> JsValue {
        match self {
            Self::Carrier(error) => carrier_error_js(vm, error),
            Self::Coded(code, message) => coded_error(vm, code, &message),
        }
    }
}

/// An `Error` whose `code` property is `code`.
fn coded_error(vm: &mut Vm, code: &str, message: &str) -> JsValue {
    let error = vm.make_type_error(message);
    let Some(ptr) = error.as_ptr().filter(|_| error.is_object()) else {
        return error;
    };
    let saved = vm.push_root(error);
    if let Ok(text) = vm.alloc_str(code) {
        let atom = vm.roots.atoms.intern("code");
        let live = vm.root_at(saved).as_ptr().unwrap_or(ptr);
        let _ = ibex_vm::object::put_own_prop_unchecked(vm, live, atom, JsValue::from_string(text));
    }
    let error = vm.root_at(saved);
    vm.pop_roots(saved);
    error
}

/// A promise already settled with `result`.
fn settled(vm: &mut Vm, result: Result<JsValue, JsValue>) -> Result<JsValue, JsValue> {
    let (state, value) = match result {
        Ok(value) => (PROMISE_FULFILLED, value),
        Err(error) => (PROMISE_REJECTED, error),
    };
    let saved = vm.push_root(value);
    let promise = alloc_promise(vm).map_err(|_| {
        vm.pop_roots(saved);
        vm.make_range_error("out of memory")
    })?;
    let promise_root = vm.push_root(JsValue::from_object(promise));
    let value = vm.root_at(saved);
    let live = vm.root_at(promise_root).as_ptr().unwrap_or(promise);
    let _ = settle_promise(vm, live, state, value);
    let promise = vm.root_at(promise_root);
    vm.pop_roots(saved);
    Ok(promise)
}

fn name_arg(vm: &mut Vm, args: &[JsValue], call: &str) -> Result<String, JsValue> {
    args.first()
        .copied()
        .and_then(|value| js_str(vm, value))
        .map(|name| name.into_owned())
        .ok_or_else(|| vm.make_type_error(&format!("secrets.{call} requires a string name")))
}

/// The frozen `exact:secrets` namespace for `principal`.
fn mint_binding(
    vm: &mut Vm,
    carrier: &Arc<ExactSecretCarrier>,
    principal: &str,
) -> Result<JsValue, JsValue> {
    let saved = vm.push_root(JsValue::UNDEFINED);
    let mut fns = Vec::with_capacity(3);
    for call in ["read", "write", "remove"] {
        let carrier = carrier.clone();
        let principal = principal.to_owned();
        let minted = vm.mint_host_cap(
            match call {
                "read" => "exact:secrets.read",
                "write" => "exact:secrets.write",
                _ => "exact:secrets.remove",
            },
            Box::new(move |vm, _this, args| {
                let outcome = run(vm, &carrier, &principal, call, args);
                settled(vm, outcome)
            }),
        );
        match minted {
            Ok((function, _)) => fns.push(vm.push_root(function)),
            Err(_) => {
                vm.pop_roots(saved);
                return Err(vm.make_range_error("capability table exhausted"));
            }
        }
    }
    let entries: Vec<(&str, JsValue)> = ["read", "write", "remove"]
        .into_iter()
        .zip(fns.iter().map(|&root| vm.root_at(root)))
        .collect();
    let binding = wrap_frozen_binding(vm, &entries);
    vm.pop_roots(saved);
    binding
}

fn run(
    vm: &mut Vm,
    carrier: &ExactSecretCarrier,
    principal: &str,
    call: &str,
    args: &[JsValue],
) -> Result<JsValue, JsValue> {
    let name = name_arg(vm, args, call)?;
    let result = match call {
        "read" => carrier.read(principal, &name).map(Some),
        "write" => {
            let Some(value) = args.get(1).copied().and_then(|v| js_str(vm, v)) else {
                return Err(
                    vm.make_type_error("secrets.write(name, value) requires a string value")
                );
            };
            let value = value.into_owned();
            carrier.write(principal, &name, Some(&value)).map(|()| None)
        }
        _ => carrier.write(principal, &name, None).map(|()| None),
    };
    match result {
        Ok(Some(Some(value))) => {
            let text = vm
                .alloc_str(&value)
                .map_err(|_| vm.make_range_error("out of memory"))?;
            Ok(JsValue::from_string(text))
        }
        Ok(Some(None)) => Ok(JsValue::NULL),
        Ok(None) => Ok(JsValue::UNDEFINED),
        Err(failure) => Err(failure.into_js_error(vm)),
    }
}
