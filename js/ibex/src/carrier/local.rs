//! An app-owned invocation keeps its Promise roots in a private realm across
//! provider completions. The session owner only runs JavaScript while starting
//! or completing a call. Dropping the call releases its realm and pending work.

use super::{IbexAppCarrier, IbexEngine, LocalAllowedMap, Reply, RuntimeFault};
use crate::{
    call_with_rooted_args, decode_plan_bytes_args_to_vm, encode_js_reply_to_plan_bytes, exc_facts,
    exc_fault, is_callable, turn_host, unwrap_promise, JsValue, PumpStop, ReplyDecodeErr, TurnHost,
};
use exact_engine_api::{valid_call_failure_code, CallFailure, CallFailureKind};
use exact_js_api::JsEngine;
use exact_js_value::{from_json_text, to_json, PlanShapes, Shape};
use exact_plan::{Plan, Value};
use ibex_vm::object::get_prop_result;
use ibex_vm::{Vm, VmError};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

/// A call to one of this plan's declared operations. Arguments and successful
/// replies use the same plan value wire format as a Contract send.
#[derive(Debug)]
pub struct LocalRequest {
    pub id: u64,
    pub package: String,
    pub operation: String,
    pub args: Vec<u8>,
}

pub(crate) struct Host {
    allowed: Rc<LocalAllowedMap>,
    pub(crate) pending: BTreeMap<u64, Shape>,
    pub(crate) requests: Vec<LocalRequest>,
    next: u64,
    pub(crate) response: Option<String>,
}

impl Host {
    fn build_allowed(plan: &Plan) -> Result<LocalAllowedMap, String> {
        let mut allowed = BTreeMap::new();
        let mut shapes = PlanShapes::new(plan);
        for row in &plan.modules {
            let package = plan.str(row.package);
            let operation = plan.str(row.declared);
            if !package.starts_with("local/") || !row.send || operation.contains('.') {
                continue;
            }
            let src = plan.source(row.source);
            let params = src.params;
            let options = match params.len {
                0 => None,
                1 => Some(shapes.shape(plan.source_params[params.start as usize].ty)?),
                _ => {
                    return Err(format!(
                        "{package}.{operation} must take one options object"
                    ))
                }
            };
            allowed.insert(
                format!("{package}#{operation}"),
                (options, shapes.shape(src.ty)?),
            );
        }
        Ok(allowed)
    }

    fn with_allowed(allowed: Rc<LocalAllowedMap>) -> Self {
        Self {
            allowed,
            pending: BTreeMap::new(),
            requests: Vec::new(),
            next: 0,
            response: None,
        }
    }
}

impl TurnHost for Host {
    fn request(&mut self, op: &str, text: &str) -> Result<String, String> {
        if op == "poll" {
            return Ok(self.response.take().unwrap_or_default());
        }
        let (options, result) = self
            .allowed
            .get(op)
            .ok_or_else(|| format!("undeclared operation {op}"))?;
        let (package, operation) = op.split_once('#').ok_or("invalid local operation")?;
        let args = match options {
            Some(shape) => vec![from_json_text(text, shape)?],
            None if text == "{}" => Vec::new(),
            None => return Err(format!("{op} takes no arguments")),
        };
        self.next += 1;
        let id = self.next;
        self.pending.insert(id, result.clone());
        self.requests.push(LocalRequest {
            id,
            package: package.into(),
            operation: operation.into(),
            args: Value::list(args).to_bytes(),
        });
        Ok(id.to_string())
    }
}

/// One session-owned app call. Drain the requests and check for a reply after
/// starting it and after each completion. A pending call needs no polling.
pub struct LocalCall {
    running: Option<Box<Invocation>>,
    reply: Option<Reply>,
}

struct Invocation {
    engine: IbexEngine,
    host: Rc<RefCell<Host>>,
    target: Option<String>,
    source: String,
    result: Option<Shape>,
    exports: usize,
    promise: usize,
    shell_pool: Weak<RefCell<Option<Vm>>>,
}

impl Drop for Invocation {
    fn drop(&mut self) {
        if self.engine.is_retired() || !self.engine.last_used_template() {
            return;
        }
        let Some(pool) = self.shell_pool.upgrade() else {
            return;
        };
        let Ok(mut slot) = pool.try_borrow_mut() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.engine.finish_turn();
        if let Some(mut vm) = self.engine.pooled_vm.take() {
            vm.host_env_mut().rng = None;
            vm.pop_roots(0);
            *slot = Some(vm);
        }
    }
}

impl IbexAppCarrier {
    pub fn start_local_call(&self, source: &str, args: &[u8]) -> LocalCall {
        self.start_issued(None, source, args)
    }

    /// Start an [`exact_engine_api::Call`] as a local call. As with [`IbexAppCarrier::answer`],
    /// only a call issued for a mutation an action `send`s may send `exact:http` requests.
    pub fn start_local_answer<C>(
        &self,
        call: &exact_engine_api::Call<C>,
        kind: exact_engine_api::Kind,
    ) -> LocalCall {
        self.start_issued(
            super::one_shot(Some((&call.target, kind))),
            &call.source,
            &call.args,
        )
    }

    fn start_issued(&self, target: Option<&str>, source: &str, args: &[u8]) -> LocalCall {
        let mut call = match Invocation::start(self, target, source, args) {
            Ok(invocation) => LocalCall {
                running: Some(Box::new(invocation)),
                reply: None,
            },
            Err(fault) => {
                return LocalCall {
                    running: None,
                    reply: Some(Reply::Called(Err(fault.to_call_failure(source)))),
                }
            }
        };
        call.resume();
        call
    }
}

impl LocalCall {
    pub fn take_reply(&mut self) -> Option<Reply> {
        self.reply.take()
    }

    pub fn take_requests(&mut self) -> Vec<LocalRequest> {
        self.running
            .as_ref()
            .map(|state| std::mem::take(&mut state.host.borrow_mut().requests))
            .unwrap_or_default()
    }

    pub fn complete(&mut self, id: u64, result: Result<Vec<u8>, String>) -> Result<(), String> {
        self.complete_reply(id, result.map_err(Host::unavailable))
    }

    pub fn complete_reply(
        &mut self,
        id: u64,
        result: Result<Vec<u8>, CallFailure>,
    ) -> Result<(), String> {
        let state = self.running.as_ref().ok_or("app call is no longer live")?;
        state.host.borrow_mut().complete(id, result)?;
        self.resume();
        Ok(())
    }

    fn resume(&mut self) {
        let state = self.running.as_mut().unwrap();
        let result = match state.pump() {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => return,
            Err(fault) => Err(state
                .engine
                .finalize_fault(fault)
                .to_call_failure(&state.source)),
        };
        self.reply = Some(Reply::Called(result));
        self.running = None;
    }
}

impl IbexAppCarrier {
    pub(crate) fn local_signature(
        &self,
        source: &str,
        args: &[u8],
    ) -> Result<&crate::CallSignature, RuntimeFault> {
        let spec = self
            .sources
            .get(source)
            .ok_or_else(|| RuntimeFault::UnknownExport {
                name: source.into(),
            })?;
        crate::wire::validate_plan_args_bytes(args, &self.plan, &spec.params)?;
        Ok(&spec.signature)
    }
}

impl Host {
    pub(crate) fn unavailable(message: String) -> CallFailure {
        CallFailure::new(CallFailureKind::Unavailable, message)
    }

    pub(crate) fn complete(
        &mut self,
        id: u64,
        result: Result<Vec<u8>, CallFailure>,
    ) -> Result<(), String> {
        let shape = self
            .pending
            .remove(&id)
            .ok_or("unknown or duplicate provider completion")?;
        let payload = result.and_then(|bytes| {
            let v = Value::from_bytes(&bytes).map_err(|e| Self::unavailable(e.to_string()))?;
            to_json(&v, &shape).map_err(Self::unavailable)
        });
        self.response = Some(match payload {
            Ok(json) => format!("{id}:+{json}"),
            // The generated pump splits at the first space, which a validated code cannot contain.
            Err(err) => match err.source_code.as_deref().and_then(valid_call_failure_code) {
                Some(code) => format!("{id}:!{code} {}", err.message),
                None => format!("{id}:-{}", err.message),
            },
        });
        Ok(())
    }

    pub(crate) fn open(carrier: &IbexAppCarrier) -> Result<Rc<RefCell<Host>>, RuntimeFault> {
        let allowed = match carrier.local_allowed.get() {
            Some(cached) => cached.clone(),
            None => {
                let built = Rc::new(
                    Host::build_allowed(&carrier.plan)
                        .map_err(|detail| RuntimeFault::BadArguments { detail })?,
                );
                let _ = carrier.local_allowed.set(built.clone());
                built
            }
        };
        Ok(Rc::new(RefCell::new(Host::with_allowed(allowed))))
    }
}

impl Invocation {
    fn start(
        carrier: &IbexAppCarrier,
        target: Option<&str>,
        source: &str,
        args: &[u8],
    ) -> Result<Self, RuntimeFault> {
        let signature = carrier.local_signature(source, args)?;
        let host = Host::open(carrier)?;
        let mut engine = carrier
            .engine_for(carrier.engine.config.clone())?
            .with_turn_host();
        let _bound = engine.turn_host.as_ref().unwrap().bind(host.clone());
        let prelude = engine.host_state.clone();
        // Each call's engine is opened alike, so what one kept of the module serves the next.
        // The call borrows it only to prepare its realm, and returns it when preparing fails
        // too. The realm, its capabilities and its promise stay the call's own.
        engine.cached = carrier.local_cache.take();
        let pool = carrier.local_shell.get_or_init(Rc::default);
        engine.pooled_vm = pool.borrow_mut().take();
        let prepared =
            engine.prepare_turn_vm(crate::ModuleRef::Carrier(&carrier.bytecode), prelude, false);
        if let Some(kept) = engine.cached.take() {
            carrier.local_cache.set(Some(kept));
        }
        let initial = prepared?;
        let vm = engine.pooled_vm.as_mut().unwrap();
        let exports = vm.push_root(initial);
        let params = decode_plan_bytes_args_to_vm(vm, args, Some(&signature.args))?;
        let ret = {
            let _gate = engine.http_gate(target, source);
            let vm = engine.pooled_vm.as_mut().unwrap();
            Host::invoke(vm, &engine.config, exports, source, params)?
        };
        let vm = engine.pooled_vm.as_mut().unwrap();
        let promise = vm.push_root(ret);
        Ok(Self {
            engine,
            host,
            target: carrier.install_http.as_ref().and(target).map(Into::into),
            source: source.into(),
            result: signature.result.clone(),
            exports,
            promise,
            shell_pool: Rc::downgrade(pool),
        })
    }

    fn pump(&mut self) -> Result<Option<Vec<u8>>, RuntimeFault> {
        let engine = &mut self.engine;
        let _gate = engine.http_gate(self.target.as_deref(), &self.source);
        let _bound = engine.turn_host.as_ref().unwrap().bind(self.host.clone());
        let deadline = engine.deadline();
        let vm = engine.pooled_vm.as_mut().unwrap();
        vm.set_deadline(deadline);
        let (outcome, _) =
            turn_host::pump_turns(vm, self.exports, self.promise, "__exactLocalPump");
        let timed = vm.budget_exhausted();
        let oom = vm.memory_exhausted();
        if timed || oom {
            return Err(exc_fault(
                &engine.config,
                crate::ExcFacts::contained(timed, oom),
            ));
        }
        let value = match outcome {
            Ok(value) => value,
            Err(PumpStop::Thrown(e)) => return Err(thrown(vm, e, &engine.config)),
            Err(PumpStop::Vm(VmError::Thrown(_))) => {
                return Err(thrown(vm, vm.roots.pending_exception, &engine.config))
            }
            Err(PumpStop::Vm(err)) => return Err(engine.map_vm_error(err, None)),
        };
        let settled = match unwrap_promise(vm, value, &self.source, &engine.config) {
            Err(RuntimeFault::UnsettledMicrotask { .. })
                if !self.host.borrow().pending.is_empty() =>
            {
                vm.set_deadline(None);
                return Ok(None);
            }
            result => result?,
        };
        Host::encode(vm, &engine.config, settled, self.result.as_ref()).map(Some)
    }
}

impl Host {
    pub(crate) fn invoke(
        vm: &mut Vm,
        config: &crate::EngineConfig,
        exports: usize,
        source: &str,
        params: std::ops::Range<usize>,
    ) -> Result<JsValue, RuntimeFault> {
        let atom = vm.roots.atoms.intern(source);
        let live = vm.root_at(exports);
        let callee = get_prop_result(vm, live, atom, None).map_err(|e| thrown(vm, e, config))?;
        if !is_callable(vm, callee) {
            return Err(RuntimeFault::UnknownExport {
                name: source.into(),
            });
        }
        call_with_rooted_args(vm, callee, params).map_err(|e| thrown(vm, e, config))
    }

    pub(crate) fn encode(
        vm: &mut Vm,
        config: &crate::EngineConfig,
        settled: JsValue,
        result: Option<&Shape>,
    ) -> Result<Vec<u8>, RuntimeFault> {
        encode_js_reply_to_plan_bytes(
            vm,
            settled,
            result,
            config.memory_limit_bytes,
            #[cfg(debug_assertions)]
            None,
        )
        .map_err(|e| match e {
            ReplyDecodeErr::Shape(why) => RuntimeFault::runtime_error(why.to_string()),
            ReplyDecodeErr::Fault(fault) => fault,
        })
    }
}

fn thrown(vm: &mut Vm, e: JsValue, config: &crate::EngineConfig) -> RuntimeFault {
    let facts = exc_facts(vm, e);
    exc_fault(config, facts)
}

// Only the hostless runner supplies immediate replies. Keep the adapter out
// of mobile builds so it cannot affect code generation for native providers.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod immediate {
    use super::*;
    use crate::carrier::refused_reply;

    // Match every request as it arrives. The enclosing promise can settle before
    // the next poll, so only delivery can wait for the pump.
    struct Immediate<F> {
        host: Rc<RefCell<Host>>,
        answer: Rc<F>,
        ready: std::collections::VecDeque<(u64, Result<Vec<u8>, String>)>,
    }

    impl<F: Fn(LocalRequest) -> Result<Vec<u8>, String>> TurnHost for Immediate<F> {
        fn request(&mut self, op: &str, text: &str) -> Result<String, String> {
            let mut host = self.host.borrow_mut();
            if op == "poll" {
                if let Some((id, answer)) = self.ready.pop_front() {
                    host.complete(id, answer.map_err(Host::unavailable))?;
                }
            }
            let reply = host.request(op, text)?;
            if let Some(request) = host.requests.pop() {
                self.ready.push_back((request.id, (self.answer)(request)));
            }
            Ok(reply)
        }
    }

    impl IbexAppCarrier {
        fn invoke_immediate(
            &mut self,
            source: &str,
            args: &[u8],
            answer: Rc<impl Fn(LocalRequest) -> Result<Vec<u8>, String> + 'static>,
        ) -> Result<Vec<u8>, RuntimeFault> {
            let turn = crate::TurnCall {
                host: Rc::new(RefCell::new(Immediate {
                    host: Host::open(self)?,
                    answer,
                    ready: Default::default(),
                })),
                pump: "__exactLocalPump".into(),
                entropy_seed: None,
            };
            let signature = self.local_signature(source, args)?.clone();
            let _bound = self
                .engine
                .turn_host
                .as_ref()
                .unwrap()
                .bind(turn.host.clone());
            self.engine.replace_retired_runtime();
            self.engine
                .exec_rooted(
                    crate::ModuleRef::Carrier(&self.bytecode),
                    source,
                    crate::ArgsInput::ValidatedBytes(args),
                    Some(&signature),
                    |why| Ok(refused_reply(signature.result.as_ref(), why)),
                    Some(&turn),
                    None,
                )
                .map(|outcome| outcome.value_bytes)
        }
    }

    impl crate::IbexCarrierWorker {
        /// Run a worker whose local operations can all be answered at issue time.
        pub fn start_with_local_replies(
            plan_bytes: Vec<u8>,
            ibc_bytes: Vec<u8>,
            config: crate::EngineConfig,
            thread_name: &str,
            answer: impl Fn(LocalRequest) -> Result<Vec<u8>, String> + Send + 'static,
        ) -> Result<Self, String> {
            Self::spawn(
                plan_bytes,
                ibc_bytes,
                config,
                thread_name,
                move |mut carrier| {
                    carrier.engine = carrier.engine.with_turn_host();
                    let answer = Rc::new(answer);
                    move |source: &str, args: &[u8]| {
                        let result = carrier.invoke_immediate(source, args, answer.clone());
                        Reply::Called(result.map_err(|fault| fault.to_call_failure(source)))
                    }
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CachedModule;
    use exact_js_api::EngineConfig;
    use exact_js_ibex_compile::compile_module;
    use exact_plan::{builder::PlanBuilder, TypeKind, TypesId};

    /// A carrier for `source`, whose `run(id)` is the app call and whose plan declares one
    /// local operation, `local/probe#wait`.
    fn open(source: &str) -> IbexAppCarrier {
        open_with(source, EngineConfig::default())
    }

    fn open_with(source: &str, config: EngineConfig) -> IbexAppCarrier {
        let mut b = PlanBuilder::new(0, 0);
        let num = b.primitive(TypeKind::Number);
        open_probe(source, config, b, num)
    }

    fn open_probe(
        source: &str,
        config: EngineConfig,
        mut b: PlanBuilder,
        result: TypesId,
    ) -> IbexAppCarrier {
        let num = b.primitive(TypeKind::Number);
        b.source("run", &[num], num);
        let wait = b.source("wait", &[], result);
        b.module(
            wait,
            ("probe", "local/probe"),
            "wait",
            true,
            false,
            "",
            "",
            "",
        );
        let ibc = compile_module("probe.ts", source).unwrap().bytes;
        IbexAppCarrier::from_plan(b.finish().unwrap(), ibc, config).unwrap()
    }

    fn start(carrier: &IbexAppCarrier, id: f64) -> LocalCall {
        carrier.start_local_call("run", &Value::list(vec![Value::Number(id)]).to_bytes())
    }

    /// Start `run(id)` and return it pending, with the id of its one request.
    fn start_pending(carrier: &IbexAppCarrier, id: f64) -> (LocalCall, u64) {
        let mut call = start(carrier, id);
        assert_eq!(call.take_reply(), None);
        let requests = call.take_requests();
        let [request] = requests.as_slice() else {
            panic!("expected one request, got {requests:?}")
        };
        assert_eq!(
            (request.package.as_str(), request.operation.as_str()),
            ("local/probe", "wait")
        );
        (call, request.id)
    }

    /// The engine of a pending call.
    fn engine_of(call: &LocalCall) -> &IbexEngine {
        &call.running.as_ref().expect("a pending call").engine
    }

    /// Answer a call's request with `value` and return the call's reply.
    fn answer(call: &mut LocalCall, request: u64, value: f64) -> Option<Reply> {
        call.complete(request, Ok(Value::Number(value).to_bytes()))
            .unwrap();
        call.take_reply()
    }

    fn number(n: f64) -> Option<Reply> {
        Some(Reply::Called(Ok(Value::Number(n).to_bytes())))
    }

    /// The message of the failure a call ended with.
    fn failure(call: &mut LocalCall) -> String {
        match call.take_reply() {
            Some(Reply::Called(Err(failure))) => failure.message,
            other => panic!("expected a failed call, got {other:?}"),
        }
    }

    /// What the carrier keeps of its module for the next local call.
    fn kept(carrier: &IbexAppCarrier) -> Option<&'static str> {
        let entry = carrier.local_cache.take();
        let kind = entry.as_ref().map(|entry| match entry.module {
            CachedModule::Template { .. } => "template",
            CachedModule::FreshEval => "fresh evaluation",
        });
        carrier.local_cache.set(entry);
        kind
    }

    #[test]
    fn numeric_reply_needs_no_host_access() {
        let c = open("export function run(id: number) { return id; }");
        let args = Value::list(vec![Value::Number(1.)]).to_bytes();
        let mut job = Invocation::start(&c, None, "run", &args).unwrap();
        let host = job.host.clone();
        let _held = host.borrow_mut();
        assert!(job.pump().unwrap().is_some());
    }

    /// `exact test` runs every call of an app with an async local operation on this worker.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn a_wrong_reply_beside_immediate_local_replies_names_its_type() {
        let source = "export function run(id: number): any { return `${id}`; }
            export function __exactLocalPump() { return false; }";
        let mut b = PlanBuilder::new(0, 0);
        let num = b.primitive(TypeKind::Number);
        b.source("run", &[num], num);
        let worker = crate::IbexCarrierWorker::start_with_local_replies(
            b.finish().unwrap().encode(),
            compile_module("probe.ts", source).unwrap().bytes,
            EngineConfig::default(),
            "immediate",
            |_| Err("no local operation is called".into()),
        )
        .unwrap();
        let args = Value::list(vec![Value::Number(1.)]).to_bytes();
        let why = Value::str("expected a number, got a string");
        assert_eq!(
            worker.call("run".into(), args),
            Reply::Called(Ok(why.to_bytes()))
        );
    }

    #[test]
    fn local_replies_keep_null_options_and_require_every_record_key() {
        let mut b = PlanBuilder::new(0, 0);
        let num = b.primitive(TypeKind::Number);
        let string = b.primitive(TypeKind::String);
        let boolean = b.primitive(TypeKind::Bool);
        let value = b.option(num);
        let reading = b.record("Reading", &[("value", value)]);
        let label = b.option(string);
        let flag = b.option(boolean);
        let nested = b.option(reading);
        let list = b.list(num);
        let samples = b.option(list);
        let values = b.list(value);
        let report = b.record(
            "Report",
            &[
                ("id", string),
                ("label", label),
                ("flag", flag),
                ("reading", nested),
                ("samples", samples),
                ("values", values),
            ],
        );
        let source = r#"
            let finish;
            export function run(id: number) {
                __exact_turn_host("local/probe#wait", "{}");
                return new Promise(resolve => { finish = resolve; });
            }
            export function __exactLocalPump() {
                const text = __exact_turn_host("poll", "");
                if (!text) return false;
                const r = JSON.parse(text.slice(3));
                if (r.id !== "a" || r.flag !== null || r.label !== null ||
                    r.samples !== null || r.values[0] !== 1 || r.values[1] !== null)
                    throw Error("wrong report");
                finish(r.reading === null ? -1 : r.reading.value === null ? 0 : r.reading.value);
                return true;
            }
        "#;
        let carrier = open_probe(source, EngineConfig::default(), b, report);
        let shape = Shape::from_plan(&carrier.plan, report).unwrap();
        for (reading, expected) in [
            (r#"{"value":42}"#, 42.),
            (r#"{"value":null}"#, 0.),
            ("null", -1.),
        ] {
            let (mut call, request) = start_pending(&carrier, 1.);
            let json = format!(
                r#"{{"id":"a","label":null,"flag":null,"reading":{reading},"samples":null,"values":[1,null]}}"#
            );
            let value = from_json_text(&json, &shape).unwrap();
            call.complete(request, Ok(value.to_bytes())).unwrap();
            assert_eq!(call.take_reply(), number(expected));
        }
        let reading = Shape::from_plan(&carrier.plan, reading).unwrap();
        assert_eq!(
            from_json_text(r#"{"value":null}"#, &reading).unwrap(),
            Value::record(vec![Value::Option(None)])
        );
        assert_eq!(
            from_json_text("{}", &reading).unwrap_err(),
            "field `value` is missing"
        );
        assert_eq!(
            from_json_text("{}", &shape).unwrap_err(),
            "field `id` is missing"
        );
    }

    /// Every call writes a global, a module `Map` and a class prototype and freezes a module
    /// object, and refuses a realm that already shows any of it.
    const DETERMINISTIC: &str = r#"
        let total = 0;
        for (let i = 0; i < 10000; i++) total += i;
        const seen = new Map();
        const token = {};
        class Box {}
        let finish;
        export function run(id: number) {
            const written = globalThis.tag || seen.size || Box.prototype.tag;
            if (total !== 49995000 || written || Object.isFrozen(token)) throw Error("dirty realm");
            globalThis.tag = id;
            seen.set("id", id);
            Box.prototype.tag = id;
            Object.freeze(token);
            if (id < 0) throw Error("refused");
            __exact_turn_host("local/probe#wait", "{}");
            return new Promise(resolve => { finish = resolve; });
        }
        export function __exactLocalPump() {
            const text = __exact_turn_host("poll", "");
            if (!text) return false;
            if (text.slice(0, 3) !== "1:+" || !Object.isFrozen(token)) throw Error("wrong reply");
            finish(globalThis.tag + seen.get("id") + Box.prototype.tag + Number(text.slice(3)));
            return true;
        }
    "#;

    /// A deterministic module is evaluated and captured by the carrier's first local call
    /// only. Each later call resets a realm of its own from that template: calls pending
    /// together, a call that throws and a call started after the others ended all find the
    /// module as it was captured.
    #[test]
    fn local_calls_share_one_template_and_keep_their_realms_apart() {
        let carrier = open(DETERMINISTIC);
        assert_eq!(kept(&carrier), None);
        let mut pending = Vec::new();
        for id in [1., 2., 3.] {
            let (call, request) = start_pending(&carrier, id);
            let engine = engine_of(&call);
            assert_eq!(
                (
                    engine.template_captures(),
                    engine.template_resets(),
                    engine.fresh_fallbacks(),
                ),
                (u64::from(id == 1.), 1, 0),
                "call {id}"
            );
            assert_eq!(kept(&carrier), Some("template"));
            pending.push((id, call, request));
        }

        // A call that throws after writing its realm leaves the template as it was.
        let mut refused = start(&carrier, -1.);
        let message = failure(&mut refused);
        assert!(message.contains("refused"), "{message}");
        assert!(refused.take_requests().is_empty());

        for (id, mut call, request) in pending.into_iter().rev() {
            assert_eq!(answer(&mut call, request, id * 10.), number(id * 13.));
        }

        let (mut last, request) = start_pending(&carrier, 4.);
        assert_eq!(engine_of(&last).template_captures(), 0);
        assert!(engine_of(&last).last_used_template());
        // A pending call owns its realm: it outlives the carrier and the template it kept.
        drop(carrier);
        assert_eq!(answer(&mut last, request, 40.), number(52.));
    }

    /// A module that calls the host while it loads is never kept as a template. The carrier
    /// keeps that decision, and each call evaluates the module against its own host:
    /// the request made while loading reaches the call that loaded it.
    #[test]
    fn a_module_that_calls_the_host_while_loading_is_evaluated_for_each_call() {
        let carrier = open(
            r#"
            const seen = new Map();
            let finish;
            const first = __exact_turn_host("local/probe#wait", "{}");
            export function run(id: number) {
                if (first !== "1" || globalThis.tag || seen.size) throw Error("dirty realm");
                globalThis.tag = id;
                seen.set("id", id);
                return new Promise(resolve => { finish = resolve; });
            }
            export function __exactLocalPump() {
                const text = __exact_turn_host("poll", "");
                if (!text) return false;
                if (text.slice(0, 3) !== "1:+") throw Error("wrong reply");
                finish(globalThis.tag + seen.get("id") + Number(text.slice(3)));
                return true;
            }
            "#,
        );
        let mut pending = Vec::new();
        for id in [1., 2., 3.] {
            let (call, request) = start_pending(&carrier, id);
            let engine = engine_of(&call);
            assert_eq!(
                (
                    engine.template_captures(),
                    engine.template_resets(),
                    engine.fresh_fallbacks(),
                ),
                (0, 0, 1),
                "call {id}"
            );
            assert_eq!(kept(&carrier), Some("fresh evaluation"));
            pending.push((id, call, request));
        }
        for (id, mut call, request) in pending.into_iter().rev() {
            assert_eq!(answer(&mut call, request, id * 10.), number(id * 12.));
        }
    }

    /// A call whose module fails to load returns what the carrier keeps of the module, so the
    /// next call does not decide again how to evaluate it.
    #[test]
    fn a_call_whose_module_fails_to_load_returns_what_the_carrier_keeps() {
        let carrier = open(
            r#"
            __exact_turn_host("local/probe#missing", "{}");
            export function run(id: number) { return id; }
            "#,
        );
        for _ in 0..2 {
            let message = failure(&mut start(&carrier, 1.));
            assert!(message.contains("undeclared operation"), "{message}");
            assert_eq!(kept(&carrier), Some("fresh evaluation"));
        }
    }

    #[test]
    fn a_local_pump_cannot_park_a_vm_after_a_containment_fault() {
        let source = r#"
            export function run(n) { return new Promise(() => {}); }
            export function __exactLocalPump() {
                const held = [];
                for (let i = 0; i < 16; ++i) held.push(new ArrayBuffer(1 << 20));
                return false;
            }
        "#;
        let mut carrier = open_with(
            source,
            EngineConfig {
                memory_limit_bytes: 8 << 20,
                runaway_timeout_ms: 0,
                ..EngineConfig::default()
            },
        );
        let message = failure(&mut start(&carrier, 1.));
        assert!(message.starts_with("[js:oom]"), "{message}");
        assert_eq!(kept(&carrier), Some("template"));
        assert!(!carrier.release_idle_vm(), "the exhausted VM was parked");
    }

    #[test]
    fn a_pending_local_call_cannot_return_its_vm_to_a_new_engine() {
        let mut carrier = open(DETERMINISTIC);
        let (mut old, request) = start_pending(&carrier, 1.);
        *carrier.engine_mut() = IbexEngine::new(EngineConfig::default()).unwrap();
        assert_eq!(answer(&mut old, request, 10.), number(13.));
        assert!(
            !carrier.release_idle_vm(),
            "a call returned its VM to a different engine"
        );
    }

    /// Replacing the carrier's engine drops what local calls kept. A template captured with
    /// unfrozen intrinsics does not serve a call made under a configuration that freezes
    /// them: that call's module loads and runs in a frozen realm.
    #[test]
    fn replacing_the_engine_drops_what_local_calls_kept() {
        let source = r#"
            const loaded = Object.isFrozen(Object.prototype);
            export function run(id: number) {
                return id + (loaded ? 1 : 0) + (Object.isFrozen(Object.prototype) ? 2 : 0);
            }
        "#;
        let unfrozen = EngineConfig {
            freeze_intrinsics: false,
            ..EngineConfig::default()
        };
        let mut carrier = open_with(source, unfrozen);
        assert_eq!(start(&carrier, 0.).take_reply(), number(0.));
        assert_eq!(kept(&carrier), Some("template"));

        *carrier.engine_mut() = IbexEngine::new(EngineConfig::default()).unwrap();
        assert_eq!(start(&carrier, 0.).take_reply(), number(3.));
        assert_eq!(kept(&carrier), Some("template"));
    }
}
