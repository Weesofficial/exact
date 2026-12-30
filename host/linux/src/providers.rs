//! Module services that a session owns, on Linux and Windows (LLP 1231.000 D29, 1271.008).
use crate::{Answer, Calls};
use exact_js_value::{from_json, Shape};
pub use exact_module_door::CallContext;
pub use exact_module_schema::Target;
use exact_module_schema::{
    local::{clipboard, linux_access, provider_interface, LinuxAccess, NOTIFICATIONS},
    ExecutionAffinity, ModuleSchema, StreamContract, StreamDecl,
};
use exact_plan::{Plan, Value};
pub use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub use exact_module_door::SessionGrants;
use exact_module_door::{
    lease::{Admission, HostCoordinatorRegistry},
    Binding, CallOrigin, ModuleDoor, PermissionState,
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{mpsc, Mutex},
    thread,
};

struct Folders {
    #[cfg(feature = "providers")]
    decoder: Mutex<Option<library::Decode>>,
    app: PathBuf,
    package: PathBuf,
}

pub struct Context {
    pub call: CallContext,
    folders: Option<Arc<Folders>>,
    cancelled: Arc<AtomicBool>,
    output: Option<Arc<Output>>,
    /// The session and the key of a call that can answer later.
    owner: Option<(Arc<Mutex<Session>>, u64)>,
    answers_later: AtomicBool,
}

impl Context {
    fn folders(&self) -> Result<&Folders, String> {
        self.folders
            .as_deref()
            .ok_or_else(|| "this session has no folder for the app's data".into())
    }

    /// The package owns this directory. Merely resolving the path creates no files.
    pub fn data_dir(&self) -> Result<&Path, String> {
        Ok(&self.folders()?.package)
    }

    /// The root of app:/data for operations that check the app's file grants.
    pub fn app_data_dir(&self) -> Result<&Path, String> {
        Ok(&self.folders()?.app)
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Answer this call with what `work` returns on a thread of its own. Return what this gives at
    /// once, and the module's next call runs. `work` gets a function that says whether the call was
    /// cancelled.
    pub fn later<T: Into<Json>>(
        &self,
        work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let reply = self
            .reply()
            .ok_or("this call has no later answer to give")?;
        later::answer(Box::new(reply), work)
    }

    /// The answer that the call then owes. None if it opens a stream or owes one already.
    fn reply(&self) -> Option<Later> {
        let (session, key) = self.owner.as_ref().filter(|_| self.output.is_none())?;
        if self.answers_later.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(Later::new(session.clone(), *key, self.cancelled.clone()))
    }

    /// The generated adapter passes it to the function that opens a stream.
    #[doc(hidden)]
    pub fn sender<T>(&self) -> Result<Sender<T>, String> {
        let output = self.output.clone().ok_or("this call opens no stream")?;
        Ok(Sender::new(output))
    }
}

pub type Fields = BTreeMap<String, Json>;
/// The byte arguments of a call, which app.ts gives beside the others.
type Bytes = BTreeMap<String, Vec<u8>>;
/// Only `writePng` gets bytes beside its text, so an app without it links none of their code.
const TAKES_BYTES: bool = cfg!(feature = "clipboard-image");

/// The generated adapter converts fields to the provider's native argument type.
pub trait Service: Send {
    fn invoke(&mut self, context: &Context, operation: &str, args: &Fields)
        -> Result<Json, String>;
}

pub struct Package {
    pub(crate) schema: ModuleSchema,
    pub(crate) open: Box<dyn FnOnce() -> Box<dyn Service> + Send>,
}

impl Package {
    pub fn linked(
        bytes: &[u8],
        open: impl FnOnce() -> Box<dyn Service> + Send + 'static,
    ) -> Result<Self, String> {
        let schema = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        Ok(Self {
            schema,
            open: Box::new(open),
        })
    }
}

#[cfg(all(target_os = "linux", any(test, feature = "providers")))]
mod commands;
#[cfg(all(target_os = "linux", any(test, feature = "providers")))]
pub(crate) use commands::*;
#[cfg(feature = "script-worker")]
mod arrays;
mod later;
mod library;
#[cfg(feature = "nearby")]
mod nearby;
#[cfg(feature = "notifications")]
pub(crate) mod notifications;
#[cfg(all(test, feature = "notifications"))]
mod portal_tests;
#[cfg(feature = "script-worker")]
mod script;
mod stream;
#[cfg(test)]
pub(crate) mod tests;
use later::Later;
pub(crate) use stream::Line;
use stream::Output;
pub use stream::Sender;

struct Export {
    folders: Option<Arc<Folders>>,
    package: String,
    operation: String,
    access: LinuxAccess,
    fields: Vec<String>,
    /// The fields that hold bytes.
    bytes: Vec<String>,
    present: bool,
    /// The window reads and writes the clipboard. Nothing shows, so it holds no presentation's place.
    reads_clipboard: bool,
    result: Shape,
    stream: Option<StreamContract>,
    /// The module as declared, where the door and the plan have text for each `bytes`.
    #[cfg(feature = "script-worker")]
    declared: Option<Arc<ModuleSchema>>,
}

impl Export {
    fn arguments(&self, args: &[Value]) -> Result<Fields, String> {
        arguments(&self.fields, args)
    }

    /// Takes the byte arguments out of `fields`, where each has its place in `given`.
    fn take_bytes(&self, fields: &mut Fields, mut given: Vec<Vec<u8>>) -> Result<Bytes, String> {
        let take = |name: &String| {
            let place = fields.remove(name);
            let index = place
                .as_ref()
                .and_then(|p| p.as_str()?.strip_prefix('@')?.parse().ok());
            let bytes = index.and_then(|index: usize| given.get_mut(index));
            let bytes = bytes.ok_or_else(|| format!("{name} takes a Uint8Array"))?;
            Ok((name.clone(), std::mem::take(bytes)))
        };
        self.bytes.iter().map(take).collect()
    }
}

fn arguments(names: &[String], args: &[Value]) -> Result<Fields, String> {
    let fields: &[Value] = match args {
        [Value::Record(fields)] => fields,
        [] => &[],
        _ => return Err("a module call takes one record".into()),
    };
    if fields.len() != names.len() {
        return Err("module argument count changed".into());
    }
    names
        .iter()
        .zip(fields)
        .map(|(key, v)| Ok((key.clone(), argument(v)?)))
        .collect()
}

fn argument(value: &Value) -> Result<Json, String> {
    Ok(match value {
        Value::Bool(b) => Json::Bool(*b),
        // An `int` of the schema refuses a fraction, also `3.0`. A `number` takes both.
        Value::Number(n) if n.fract() == 0. && n.abs() < (1u64 << 53) as f64 => {
            Json::from(*n as i64)
        }
        Value::Number(n) if n.is_finite() => Json::from(*n),
        Value::Option(value) => value.as_deref().map_or(Ok(Json::Null), argument)?,
        Value::List(items) => items.iter().map(argument).collect::<Result<_, _>>()?,
        _ => Json::from(value.as_str().ok_or("unsupported module argument")?),
    })
}

struct Job {
    key: u64,
    queued: bool,
    superseded: bool,
    /// The number that the status item shows once the call has succeeded.
    #[cfg(feature = "notifications")]
    badge: Option<(u32, futures_channel::mpsc::UnboundedSender<u32>)>,
    context: Context,
    operation: String,
    arguments: Fields,
}

struct Pending {
    id: u64,
    present: bool,
    cancelled: Arc<AtomicBool>,
    answer: Option<Answer>,
    result: Shape,
    line: Option<Arc<Line>>,
}

struct Session {
    door: ModuleDoor,
    leases: HostCoordinatorRegistry,
    pending: BTreeMap<u64, Pending>,
}

impl Session {
    fn admit(
        &mut self,
        export: &Export,
        key: u64,
        arguments: Fields,
        bytes: &Bytes,
        activated: bool,
        foreground: bool,
    ) -> Result<Job, String> {
        if export.present && self.pending.values().any(|p| p.present) {
            return Err("editor busy".into());
        }
        self.door.clear_trace();
        if self.pending.contains_key(&key) {
            return Err("the module call has no answer yet".into());
        }
        let admitted = if !TAKES_BYTES || bytes.is_empty() {
            self.door.admit_call(
                &mut self.leases,
                &export.package,
                &export.operation,
                &arguments,
                key,
                CallOrigin::App,
                activated,
                foreground,
                false,
                None,
                export.present.then_some(key),
            )
        } else {
            let bytes: Vec<_> = bytes.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
            self.door.admit_call_with_bytes(
                &mut self.leases,
                &export.package,
                &export.operation,
                &arguments,
                &bytes,
                key,
                CallOrigin::App,
                activated,
                foreground,
            )
        };
        let (call, admission) = admitted.map_err(|e| match e {
            exact_module_door::DoorError::UserActivationRequired { .. }
                if export.package == exact_module_schema::local::app_icon::PACKAGE_ID =>
            {
                "Presentation needs a foreground user action".to_owned()
            }
            // The length is all that the door checks of bytes.
            exact_module_door::DoorError::InvalidArgument { field, .. }
                if TAKES_BYTES && bytes.contains_key(&field) =>
            {
                "PAYLOAD_TOO_LARGE".to_owned()
            }
            _ => format!("{e:?}"),
        })?;
        let queued = matches!(admission, Admission::Queued(_)) && export.package == NOTIFICATIONS;
        if !queued && !matches!(admission, Admission::Acquired(_)) {
            self.door.cancel_call(&mut self.leases, call.request_id);
            return Err("the provider could not acquire its lease".into());
        }
        Ok(Job {
            key,
            queued,
            superseded: false,
            #[cfg(feature = "notifications")]
            badge: None,
            context: Context {
                call,
                folders: export.folders.clone(),
                cancelled: Arc::default(),
                output: None,
                owner: None,
                answers_later: AtomicBool::new(false),
            },
            operation: export.operation.clone(),
            arguments,
        })
    }

    /// Whether the window presents it, and its stream to close once nothing holds the session.
    fn retire(&mut self, key: u64) -> (bool, Option<Arc<Line>>) {
        if let Some(p) = self.pending.get_mut(&key) {
            if let Some(answer) = p.answer.take() {
                p.cancelled.store(true, Ordering::Release);
                self.door.cancel_call(&mut self.leases, p.id);
                answer.discard();
                return (p.present, p.line.take());
            }
        }
        (false, None)
    }

    fn finish(
        &mut self,
        key: u64,
        mut result: Result<Json, String>,
    ) -> Option<(Answer, Result<Value, String>)> {
        let p = self.pending.remove(&key)?;
        let answer = p.answer?;
        if let Err(e) = self.door.deliver_reply(&mut self.leases, p.id, &result) {
            self.door.cancel_call(&mut self.leases, p.id);
            result = Err(format!("module reply refused: {e:?}"));
        }
        let value = result.and_then(|value| from_json(&value, &p.result));
        Some((answer, value))
    }
}

fn complete(shared: &Mutex<Session>, key: u64, result: Result<Json, String>) {
    let finished = shared.lock().unwrap().finish(key, result);
    if let Some((answer, result)) = finished {
        answer.give(result);
    }
}

struct Worker {
    open: Option<Box<dyn FnOnce() -> Box<dyn Service> + Send>>,
    tx: Option<mpsc::Sender<Job>>,
    retired: Arc<AtomicBool>,
}

impl Worker {
    fn dispatch(&mut self, shared: &Arc<Mutex<Session>>, job: Job) {
        let key = job.key;
        let dispatched = self.sender(shared.clone()).and_then(|tx| {
            tx.send(job)
                .map_err(|_| "module dispatch unavailable".into())
        });
        if let Err(e) = dispatched {
            complete(shared, key, Err(e));
        }
    }

    fn sender(&mut self, shared: Arc<Mutex<Session>>) -> Result<&mpsc::Sender<Job>, String> {
        if self.retired.load(Ordering::Acquire) {
            return Err("provider retired".into());
        }
        if let Some(open) = self.open.take() {
            let (tx, rx) = mpsc::channel::<Job>();
            let retired = self.retired.clone();
            thread::Builder::new()
                .name("module".into())
                .spawn(move || {
                    let mut factory = Some(open);
                    let mut service = None;
                    for mut job in rx {
                        // Calls to one package run in order. The preceding reply or
                        // cancellation grants the next queued request its lease.
                        let leased = !job.queued
                            || shared
                                .lock()
                                .unwrap()
                                .door
                                .pending_call(job.context.call.request_id)
                                .is_some_and(|call| call.lease.is_some());
                        // A retired call keeps its place until execution or dequeue has ended.
                        let reply = if !leased
                            || job.context.cancelled()
                            || retired.load(Ordering::Acquire)
                        {
                            Err("provider retired".into())
                        } else if job.superseded {
                            Ok(Json::Null)
                        } else {
                            job.context.owner = Some((shared.clone(), job.key));
                            catch_unwind(AssertUnwindSafe(|| {
                                let instance =
                                    service.get_or_insert_with(|| factory.take().unwrap()());
                                instance.invoke(&job.context, &job.operation, &job.arguments)
                            }))
                            .unwrap_or_else(|_| {
                                retired.store(true, Ordering::Release);
                                Err("provider panicked".into())
                            })
                        };
                        #[cfg(feature = "notifications")]
                        if let Some((count, badge)) = job.badge.filter(|_| reply.is_ok()) {
                            if !job.superseded {
                                let _ = badge.unbounded_send(count);
                            }
                        }
                        if *job.context.answers_later.get_mut() {
                            continue;
                        }
                        // A stream that has begun answers when its last sender is dropped.
                        if reply.is_err() || job.context.output.is_none() {
                            complete(&shared, job.key, reply);
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.tx = Some(tx);
        }
        self.tx
            .as_ref()
            .ok_or_else(|| "provider unavailable".into())
    }
}

/// A queued write loses its owner on the first focus loss, even if focus returns.
#[derive(Default)]
pub struct Foreground(Mutex<Option<Arc<()>>>);

impl Foreground {
    pub fn set(&self, active: bool) {
        let mut current = self.0.lock().unwrap();
        if active != current.is_some() {
            *current = active.then(|| Arc::new(()));
        }
    }

    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn interval(&self) -> Option<std::sync::Weak<()>> {
        self.0.lock().unwrap().as_ref().map(Arc::downgrade)
    }

    pub(crate) fn active(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

/// What the window does for a presentation, on the thread that owns it.
pub enum Notice {
    #[cfg(feature = "clipboard")]
    Write(std::sync::Weak<()>, String),
    Read(Presentation),
    Open(Presentation),
    Cancel(u64),
}

/// An operation that a person's press started in the window.
pub struct Presentation {
    shared: Arc<Mutex<Session>>,
    pub package: String,
    pub operation: String,
    pub access: LinuxAccess,
    pub arguments: Fields,
    #[cfg(feature = "clipboard-image")]
    pub bytes: Bytes,
    pub key: u64,
    cancelled: Arc<AtomicBool>,
    pub retired: Arc<AtomicBool>,
    #[cfg(feature = "clipboard-read")]
    output: Option<Arc<Output>>,
}

impl Presentation {
    /// Where the values of a stream go. The stream ends when the last sender is dropped.
    #[cfg(feature = "clipboard-read")]
    pub fn sender(&mut self) -> Option<Sender<Json>> {
        self.output.take().map(|output| Sender::new(output))
    }

    pub fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire) && !self.retired.load(Ordering::Acquire)
    }

    pub fn finish(self, result: Result<Json, String>) {
        complete(&self.shared, self.key, result);
    }
}

/// The one way in for a module call, from Contract or from app.ts.
struct Gate {
    foreground: Arc<Foreground>,
    present: Mutex<Option<Present>>,
    shared: Arc<Mutex<Session>>,
    exports: BTreeMap<String, Export>,
    workers: Mutex<BTreeMap<String, Worker>>,
    #[cfg(feature = "notifications")]
    destinations: Option<Box<Plan>>,
}

type Present = Box<dyn Fn(Notice) -> bool + Send>;

pub struct Services {
    #[cfg(feature = "script-worker")]
    script: Option<script::Script>,
    #[cfg(all(feature = "queries", feature = "providers"))]
    queries: Option<crate::live::Queries>,
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    methods: BTreeMap<String, Method>,
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    pub(crate) mounts: Mounts,
    pub foreground: Arc<Foreground>,
    gate: Arc<Gate>,
    #[cfg(feature = "notifications")]
    reminders: Vec<Job>,
    #[cfg(feature = "notifications")]
    badge: Option<futures_channel::mpsc::UnboundedSender<u32>>,
}

impl Services {
    /// Whether a linked package answers `source`.
    pub fn answers(&self, source: &str) -> bool {
        self.gate.exports.contains_key(source)
    }

    /// Answer the plan's other sources with app.ts, which can call the linked packages.
    #[cfg(feature = "script-worker")]
    pub fn run_script(&mut self, plan: &Plan, module: Vec<u8>) -> Result<(), String> {
        let script = script::Script::open(plan.clone(), module, self.gate.clone())?;
        self.script = Some(script);
        Ok(())
    }

    #[cfg(feature = "script-worker")]
    pub fn runs_script(&self) -> bool {
        self.script.is_some()
    }

    /// Answer the plan's other sources with the worker in `file`, and serve its needs from `host`.
    /// The caller joins its supervisor once the window has dropped these services.
    #[cfg(all(feature = "queries", feature = "providers"))]
    pub(crate) fn run_queries(
        &mut self,
        file: std::path::PathBuf,
        host: crate::live::Needs,
    ) -> Result<std::thread::JoinHandle<()>, String> {
        let (queries, supervisor) = crate::live::Queries::start(file, host)?;
        self.queries = Some(queries);
        Ok(supervisor)
    }

    #[cfg(feature = "providers")]
    pub(crate) fn commands_views(&self) -> bool {
        !self.methods.is_empty()
    }

    /// The numbers that the app puts on its icon, oldest first.
    #[cfg(all(feature = "notifications", any(test, feature = "tray")))]
    pub(crate) fn badges(&mut self) -> futures_channel::mpsc::UnboundedReceiver<u32> {
        let (send, counts) = futures_channel::mpsc::unbounded();
        self.badge = Some(send);
        counts
    }

    /// Give the window what it presents. Without one, a presentation is refused.
    pub fn connect(&mut self, send: Present) {
        *self.gate.present.lock().unwrap() = Some(send);
    }

    #[cfg(feature = "providers")]
    pub(crate) fn retirement(&self, package: &str) -> Result<Arc<AtomicBool>, String> {
        let workers = self.gate.workers.lock().unwrap();
        workers
            .get(package)
            .map(|worker| worker.retired.clone())
            .ok_or_else(|| format!("missing Linux owner {package}"))
    }

    /// Link each package that `plan` calls. A package opens at its first call.
    pub fn start(
        plan: &Plan,
        packages: Vec<Package>,
        grants: SessionGrants,
        app_dir: Option<&Path>,
        target: Target,
    ) -> Result<Self, String> {
        let mut exports = BTreeMap::new();
        #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
        let mut methods = BTreeMap::new();
        let mut workers = BTreeMap::new();
        let mut schemas = Vec::new();
        for Package { mut schema, open } in packages {
            let package = &schema.package_id;
            let access = match target {
                Target::Linux => linux_access(&schema)?,
                _ => LinuxAccess::Plain,
            };
            if *package != clipboard::PACKAGE_ID {
                exact_module_schema::local::check_operation_modes(plan, &schema)?;
            }
            let streams = schema.streams.iter().map(StreamDecl::call);
            schema.operations.extend(streams.collect::<Vec<_>>());
            let local = schema.kind == exact_module_schema::ModuleKind::AppLocal;
            #[cfg(feature = "script-worker")]
            let declared = local.then(|| Arc::new(schema.clone()));
            if local {
                schema.bytes_as_text();
            }
            let package = &schema.package_id;
            let folders = if local {
                let slug = exact_module_schema::local::slug(package)?;
                app_dir.map(|dir| {
                    Arc::new(Folders {
                        #[cfg(feature = "providers")]
                        decoder: Mutex::default(),
                        app: dir.into(),
                        package: dir.join("modules").join(slug),
                    })
                })
            } else if package == NOTIFICATIONS {
                app_dir.map(|dir| {
                    Arc::new(Folders {
                        #[cfg(feature = "providers")]
                        decoder: Mutex::default(),
                        app: dir.into(),
                        package: dir.into(),
                    })
                })
            } else {
                None
            };
            if workers.contains_key(package) {
                return Err(format!("invalid module {package}"));
            }
            for row in plan
                .modules
                .iter()
                .filter(|m| provider_interface(plan.str(m.package)) == package)
                .filter(|m| !exact_core_plan::clipboard_module(plan, m))
            {
                let result = &plan.sources[row.source.0 as usize];
                let source = plan.str(result.name);
                #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
                if let Some((view, name)) = plan.str(row.declared).split_once('.') {
                    let method =
                        Method::link(&schema, view, name, plan.str(row.substitute), || {
                            Shape::from_plan(plan, result.ty)
                        })?;
                    if row.live || methods.insert(source.to_owned(), method).is_some() {
                        return Err(format!("invalid Linux view command {source}"));
                    }
                    continue;
                }
                let op = schema
                    .operations
                    .iter()
                    .find(|o| o.name == plan.str(row.declared))
                    .ok_or_else(|| format!("unlinked operation {source}"))?;
                let mut fields = op.args.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
                fields.sort();
                let bytes = op.args.iter();
                let bytes =
                    bytes.filter(|a| matches!(a.ty, exact_module_schema::TypeRef::Bytes { .. }));
                exports.insert(
                    source.to_string(),
                    Export {
                        folders: folders.clone(),
                        package: package.clone(),
                        operation: op.name.clone(),
                        access,
                        fields,
                        bytes: bytes.map(|a| a.name.clone()).collect(),
                        // The number on the icon needs the main thread only where the toolkit shows it.
                        present: op.affinity == ExecutionAffinity::Main
                            && *package != NOTIFICATIONS,
                        reads_clipboard: target == Target::Linux
                            && *package == clipboard::PACKAGE_ID,
                        result: Shape::from_plan(plan, result.ty)?,
                        stream: schema
                            .streams
                            .iter()
                            .find(|stream| stream.name == op.name)
                            .map(|stream| stream.contract),
                        #[cfg(feature = "script-worker")]
                        declared: declared.clone(),
                    },
                );
            }
            workers.insert(
                package.clone(),
                Worker {
                    open: Some(open),
                    tx: None,
                    retired: Arc::default(),
                },
            );
            schemas.push(schema);
        }
        let local = plan
            .modules
            .iter()
            .filter(|m| !exact_core_plan::clipboard_module(plan, m));
        let linked = exports.len();
        #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
        let linked = linked + methods.len();
        if linked != local.count() {
            return Err("unlinked or duplicate operation".into());
        }
        let bindings: Vec<_> = schemas
            .iter()
            .map(|schema| {
                let slices = schema.slices.iter().map(|s| s.name.clone()).collect();
                (schema.package_id.clone(), slices)
            })
            .collect();
        let mut door = ModuleDoor::new(1, 1, target, schemas, grants, false)?;
        for (id, slices) in bindings {
            let permission = if id == NOTIFICATIONS {
                PermissionState::Prompt
            } else {
                PermissionState::Granted
            };
            door.bind_package(&id, "default", Binding::Real, slices, true, permission)
                .map_err(|e| format!("{e:?}"))?;
        }
        let shared = Arc::new(Mutex::new(Session {
            door,
            leases: Default::default(),
            pending: BTreeMap::new(),
        }));
        let foreground = Arc::<Foreground>::default();
        Ok(Self {
            #[cfg(feature = "script-worker")]
            script: None,
            #[cfg(all(feature = "queries", feature = "providers"))]
            queries: None,
            foreground: foreground.clone(),
            #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
            mounts: Mounts::default(),
            #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
            methods,
            gate: Arc::new(Gate {
                foreground,
                present: Mutex::default(),
                shared,
                exports,
                workers: Mutex::new(workers),
                #[cfg(feature = "notifications")]
                destinations: exact_module_schema::local::routed_reminders(plan)
                    .then(|| Box::new(plan.clone())),
            }),
            #[cfg(feature = "notifications")]
            reminders: Vec::new(),
            #[cfg(feature = "notifications")]
            badge: None,
        })
    }
}

impl Gate {
    fn notify(&self, notice: Notice) -> bool {
        let present = self.present.lock().unwrap();
        present.as_ref().is_some_and(|send| send(notice))
    }

    fn cancel(&self, key: u64) {
        let (presented, line) = self.shared.lock().unwrap().retire(key);
        if let Some(line) = line {
            line.close();
        }
        if presented {
            self.notify(Notice::Cancel(key));
        }
    }

    fn dispatch(&self, package: &str, job: Job) {
        let mut workers = self.workers.lock().unwrap();
        workers
            .get_mut(package)
            .unwrap()
            .dispatch(&self.shared, job);
    }

    /// Admit a call. A service's job comes back for the caller to dispatch. The window and a
    /// refusal need nothing more.
    fn admit<'a>(
        &self,
        export: Option<&'a Export>,
        args: &[Value],
        given: Vec<Vec<u8>>,
        answer: Answer,
    ) -> Option<(&'a str, Job)> {
        let key = answer.key();
        let prepare = || {
            let export = export.ok_or("unknown module operation")?;
            let mut fields = export.arguments(args)?;
            let bytes = if TAKES_BYTES {
                export.take_bytes(&mut fields, given)?
            } else {
                Bytes::new()
            };
            #[cfg(feature = "notifications")]
            if export.package == NOTIFICATIONS {
                notifications::validate(&fields, self.destinations.as_deref())?;
            }
            // The lock stays until the call is in `pending`: the end of the session on another
            // thread cancels only what it finds there.
            let mut session = self.shared.lock().unwrap();
            let active = self.foreground.active();
            let job = session.admit(export, key, fields, &bytes, answer.activated, active)?;
            Ok((export, job, bytes, session))
        };
        #[cfg_attr(not(feature = "clipboard-image"), allow(unused_variables))]
        let (export, mut job, bytes, mut session) = match prepare() {
            Ok(request) => request,
            Err(e) => {
                answer.give(Err(e));
                return None;
            }
        };
        let line = export
            .stream
            .map(|policy| Arc::new(Line::new(policy, export.result.clone())));
        job.context.output = line.clone().map(|line| {
            Arc::new(Output {
                line,
                mailbox: answer.mailbox().clone(),
                session: self.shared.clone(),
                key,
            })
        });
        session.pending.insert(
            key,
            Pending {
                id: job.context.call.request_id,
                present: export.present,
                cancelled: job.context.cancelled.clone(),
                answer: Some(answer),
                result: export.result.clone(),
                line,
            },
        );
        drop(session);
        if export.present || export.reads_clipboard {
            let request = Presentation {
                shared: self.shared.clone(),
                package: export.package.clone(),
                access: export.access,
                operation: job.operation,
                arguments: job.arguments,
                #[cfg(feature = "clipboard-image")]
                bytes,
                key,
                cancelled: job.context.cancelled,
                retired: self.workers.lock().unwrap()[&export.package]
                    .retired
                    .clone(),
                #[cfg(feature = "clipboard-read")]
                output: job.context.output,
            };
            let notice = if export.reads_clipboard {
                Notice::Read(request)
            } else {
                Notice::Open(request)
            };
            if !self.notify(notice) {
                complete(&self.shared, key, Err("editor unavailable".into()));
            }
            return None;
        }
        Some((&export.package, job))
    }
}

/// A panic that unwinds out of a call ends the session. What a worker shares is behind a
/// mutex, which remembers it.
impl std::panic::UnwindSafe for Services {}

impl Calls for Services {
    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn view_command(&self, name: &str, args: &[Value]) -> Option<ViewCommand> {
        let method = self.methods.get(name)?;
        let owner = self.foreground.interval()?;
        let mut fields = arguments(&method.fields, args).ok()?;
        let target = fields.remove("target")?;
        let address = self.mounts.unique(&method.tag, target.as_str()?)?;
        Some(ViewCommand {
            owner,
            address,
            name: method.name.clone(),
            fields,
            result: method.result.clone(),
            answer: None,
        })
    }

    #[cfg(feature = "clipboard")]
    fn write_text(&self, text: &str) {
        let owner = self.foreground.interval();
        if let Some(owner) = owner {
            self.gate.notify(Notice::Write(owner, text.to_owned()));
        }
    }

    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        #[cfg(feature = "script-worker")]
        if let Some(script) = &self.script {
            script.cancel(key);
        }
        #[cfg(all(feature = "queries", feature = "providers"))]
        if let Some(queries) = &mut self.queries {
            queries.cancel(key);
        }
        self.gate.cancel(key);
    }

    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        // `view_command` found no view for it.
        #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
        if self.methods.contains_key(source) {
            return answer.complete(Err(target_gone()));
        }
        #[cfg(feature = "script-worker")]
        if let Some(script) = self.script.as_ref().filter(|_| !self.answers(source)) {
            return script.call(source, args, answer);
        }
        #[cfg(all(feature = "queries", feature = "providers"))]
        if !self.answers(source) {
            if let Some(queries) = &mut self.queries {
                return queries.call(source, args, answer);
            }
        }
        let export = self.gate.exports.get(source);
        let Some((package, job)) = self.gate.admit(export, args, Vec::new(), answer) else {
            return;
        };
        #[cfg(feature = "notifications")]
        if package == NOTIFICATIONS {
            // The portal may acknowledge a post before the desktop assigns it
            // an id. Send only the last valid post or cancellation per id this turn.
            // The two calls for the number on the icon have no id, so the last one counts.
            for prior in &mut self.reminders {
                if prior.arguments.get("id") == job.arguments.get("id") {
                    prior.superseded = true;
                }
            }
            self.reminders.push(job);
            return;
        }
        self.gate.dispatch(package, job);
    }

    #[cfg(feature = "notifications")]
    fn flush_reminders(&mut self) {
        for mut job in self.reminders.drain(..) {
            job.badge =
                notifications::badge(&job.operation, &job.arguments).zip(self.badge.clone());
            self.gate.dispatch(NOTIFICATIONS, job);
        }
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        let mut session = self.gate.shared.lock().unwrap();
        let keys: Vec<_> = session.pending.keys().copied().collect();
        let lines: Vec<_> = keys
            .into_iter()
            .filter_map(|key| session.retire(key).1)
            .collect();
        let Session { door, leases, .. } = &mut *session;
        door.destroy(leases);
        drop(session);
        for line in lines {
            line.close();
        }
    }
}
