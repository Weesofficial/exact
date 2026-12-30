//! Run an authored hostless test against an isolated session.
use crate::api::{Answer, Commit, Op, Range, Recorded, TestOrientation, Unmeasured, Until};
use crate::client::Client;
use crate::startup::AppPlan;
use crate::test_faults::Faults;
use crate::{Carrying, Hosts, Started};
use contract_syntax::{MidiStep, Span, Step, TapForm, TestDecl};
use exact_core_engine::{Compiled, CoreEngine};
use exact_engine_api::{Answered, Event, Question, TestClock, Verdict, DEFAULT_VIEWPORT};
use exact_origin_state::time::WallTime;
use exact_plan::Plan;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

pub use crate::origin::observed::start_observed_module_collection;
pub use crate::origin::verification_collection;
pub use crate::startup::SuitePlan;
pub use crate::test_faults::offline_account;
pub use crate::test_faults::{Failure, Hit};
pub use exact_js_ibex::LocalRequest;
pub use fetch::checks_requests;
use fetch::take_requests;
use lines::run_lines;

/// Answers the package calls from app.ts for a verifier. Arguments and replies use plan values.
/// The request names the package as the plan links it: `local/@exact/…` for an Exact package.
pub type NativeAnswers =
    Box<dyn Fn(LocalRequest) -> Result<Vec<u8>, exact_engine_api::CallFailure> + Send>;

/// Answers a package call that Contract makes itself, by its source and encoded arguments.
/// `None` leaves the call pending.
pub type DirectAnswers = Arc<dyn Fn(&str, &[u8]) -> Option<exact_engine_api::Reply> + Send + Sync>;

mod calls;
pub(crate) mod clock;
mod cookies;
mod drag;
mod emit;
pub(crate) mod expect;
pub(crate) mod fetch;
mod input;
pub(crate) mod launch;
pub(crate) mod layout;
pub use launch::{stored, Settings};
mod lines;
mod midi;
mod request;
pub(crate) mod secrets;
pub(crate) mod unarranged;

use calls::*;
pub use calls::{action_button, ambiguous_action, disabled_action, unoffered_action};

/// The source records kept by the hostless test session.
#[derive(Clone, Copy)]
pub enum CompileMode {
    Development,
    /// A session on a platform's own files, still without its host.
    DevelopmentFor(&'static str),
    Authored,
    AuthoredFor(&'static str),
    Verification,
    VerificationFor(&'static str),
}

impl CompileMode {
    /// The mode of authored tests for `platform`, or without one.
    pub(crate) fn authored(platform: Option<&'static str>) -> Self {
        platform.map_or(Self::Authored, Self::AuthoredFor)
    }

    pub(crate) fn development(platform: Option<&'static str>) -> Self {
        platform.map_or(Self::Development, Self::DevelopmentFor)
    }

    pub fn verification(platform: Option<&'static str>) -> Self {
        platform.map_or(Self::Verification, Self::VerificationFor)
    }

    /// The platform whose files the engine runs.
    pub(crate) fn platform(self) -> Option<&'static str> {
        match self {
            Self::DevelopmentFor(platform)
            | Self::AuthoredFor(platform)
            | Self::VerificationFor(platform) => Some(platform),
            _ => None,
        }
    }

    pub(crate) fn is_verification(self) -> bool {
        matches!(self, Self::Verification | Self::VerificationFor(_))
    }

    pub(crate) fn is_authored(self) -> bool {
        matches!(self, Self::Authored | Self::AuthoredFor(_))
    }

    /// A compiler session for an engine of this mode. Every mode for a platform compiles what
    /// the platform's authored tests run.
    pub fn compiler(self) -> contract::CompileSession {
        match self {
            Self::Development | Self::Verification => contract::CompileSession::for_target(None),
            _ => contract::CompileSession::for_test(self.platform()),
        }
    }

    pub(crate) fn compile(
        self,
        entry: &Path,
    ) -> Result<(Plan, contract::SourceMap), contract::CompileError> {
        let mut session = self.compiler();
        match self {
            _ if self.is_verification() => session.compile_path_for_verification(entry),
            _ => session.compile_path_mapped(entry),
        }
    }

    /// Compile `entry` with the collection port.
    pub(crate) fn compile_ported(
        self,
        entry: &Path,
    ) -> Result<contract::PortCompiled, contract::CompileError> {
        let capture = match self {
            _ if self.is_verification() => contract_lower::CaptureSites::Verification,
            _ => contract_lower::CaptureSites::WithOmissions,
        };
        self.compiler().compile_path_captured(entry, capture)
    }

    pub(crate) fn compiled(self, app: &Path) -> Result<Compiled, String> {
        self.compiled_with_refusal(app, |error| error.to_string())
    }

    pub(crate) fn compiled_with_refusal(
        self,
        app: &Path,
        refuse: impl FnOnce(contract::CompileError) -> String,
    ) -> Result<Compiled, String> {
        let entry = entry(app);
        let (plan, map) = self.compile(&entry).map_err(refuse)?;
        let directory = match self.is_authored() {
            true => app.to_owned(),
            false => (entry.parent().unwrap_or(app).canonicalize()).map_err(|e| e.to_string())?,
        };
        Compiled::mapped(plan, &map, directory)
    }

    /// Start a source-backed engine with this mode's development records.
    pub fn engine(self, app: &Path) -> Result<CoreEngine, String> {
        self.start(&self.compiled(app)?, crate::identity(app))
    }

    pub(crate) fn start(self, app: &Compiled, session: u64) -> Result<CoreEngine, String> {
        match self {
            Self::Development | Self::DevelopmentFor(_) => CoreEngine::compiled(app, session),
            Self::Verification | Self::VerificationFor(_) => {
                CoreEngine::compiled_for_verification(app, session)
            }
            Self::Authored | Self::AuthoredFor(_) => {
                let plan = app.plan();
                let accounts = plan.account_call().is_some()
                    || plan.fetches.iter().any(|row| {
                        plan.fetch_parts(row.headers)
                            .any(|(_, v)| v.contains("{secret:"))
                    });
                CoreEngine::compiled_for_test(app, session, accounts)
            }
        }
    }
}

/// The Contract file a session for `app` compiles: the app directory's
/// `app.contract`, or the component file `exact test` runs standalone (LLP
/// 1191 S4b), which the session is given in place of a directory.
pub(crate) fn entry(app: &Path) -> std::path::PathBuf {
    match app.is_file() {
        true => app.to_path_buf(),
        false => app.join("app.contract"),
    }
}

/// A component `root` tested standalone has no app directory, so no data
/// module to answer the app's own sources: one that asks any is refused.
pub(crate) fn standalone(root: &str, plan: &Plan) -> Result<(), String> {
    let asked = exact_core_plan::app_sources(plan);
    if asked.is_empty() {
        return Ok(());
    }
    let asked = asked.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>();
    Err(format!(
        "`{root}` asks {}, which only an app's data module answers, and a component tested standalone has no app: give each source a `url`, or test `{root}` through the app's tests",
        asked.join(", ")
    ))
}

/// An app and the build shared by its isolated sessions.
#[derive(Clone, Copy)]
pub struct TestApp<'a> {
    pub path: &'a Path,
    pub fixtures: &'a Path,
    pub carrying: &'a Carrying,
    pub suite: Option<&'a SuitePlan<'a>>,
    /// The platform whose files the sessions run on. Without one they run on the shared files.
    pub platform: Option<&'static str>,
}

impl<'a> TestApp<'a> {
    pub fn new(path: &'a Path, carrying: &'a Carrying) -> Self {
        Self {
            path,
            fixtures: if path.is_file() {
                path.parent().unwrap_or(path)
            } else {
                path
            },
            carrying,
            suite: None,
            platform: None,
        }
    }

    pub fn start_replay(self, dir: &Path, mode: CompileMode) -> Result<Started, String> {
        self.start(dir, mode, None)
    }

    fn start(
        self,
        dir: &Path,
        mode: CompileMode,
        opening: Option<(Case, &[Step])>,
    ) -> Result<Started, String> {
        let options = (
            Hosts::default(),
            self.suite,
            opening,
            Some(dir.join("data")),
            mode,
        );
        crate::start_chosen(
            dir,
            self.path,
            options,
            self.carrying.clone(),
            crate::app_calls,
        )
    }

    pub fn run<T>(
        self,
        test: &TestDecl,
        mode: CompileMode,
        read: impl FnOnce(&mut Client, TestResult) -> Result<T, String>,
    ) -> CaseResult<T> {
        if let Some(reason) = host_requirement_at(test) {
            return Err(reason);
        }
        let faults = Faults::watching(test);
        let root = entry(self.path);
        let root = root.parent().unwrap_or(self.path);
        let undeclared = contract::check_test_secrets(root, test.steps.iter());
        if let Some(first) = undeclared.into_iter().next() {
            return Err(first);
        }
        {
            let mut table = faults.lock();
            table.secrets = secrets::Secrets::new(root.into());
            table.root = root.into();
            table.fixtures = self.fixtures.into();
        }
        run_case(self, test, mode, &faults, read).map_err(|why| (faults.lock().active_step, why))
    }

    /// The mode of the verifier's own sessions.
    pub fn verification(self) -> CompileMode {
        CompileMode::verification(self.platform)
    }

    /// Keep the input record across reloads, including replies served by fixtures.
    pub fn authored(self, test: &TestDecl) -> CaseResult<TestResult> {
        let mode = CompileMode::authored(self.platform);
        self.run(test, mode, |client, mut result| {
            result.turns.extend(recorded(client, Range::Since(None))?);
            result.checkpoint = Some(client.checkpoint());
            Ok(result)
        })
    }
}

pub fn start_replay(
    dir: &Path,
    app: &Path,
    carrying: Carrying,
    mode: CompileMode,
) -> Result<Started, String> {
    TestApp::new(app, &carrying).start_replay(dir, mode)
}

pub fn parse(app: &Path, source: &str, mode: CompileMode) -> Result<Vec<TestDecl>, String> {
    let tests = contract::app_tests(source, &entry(app)).map_err(|error| error.to_string())?;
    check_calls(&tests, app, mode, None)?;
    Ok(tests)
}

pub(super) fn test_plan(compiled: &contract::PortCompiled) -> &Plan {
    match compiled {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(app) => app.plan.plan(),
    }
}

pub fn syntax_finding(
    file: &Path,
    text: &str,
    error: &contract::CompileError,
) -> exact_diag::Diagnostic {
    use exact_diag::{ids, Applicability, Diagnostic, Fix};
    let code = format!("[{}]", error.id);
    let mut finding = Diagnostic::new(ids::CHECK_FINDING, format!("{code} {}", error.message))
        .actual(code)
        .fix(Fix::command(
            "Explain the syntax",
            Applicability::None,
            ["exact", "explain", &error.id],
        ));
    finding.range =
        contract::edits::diagnostic_ranges(file.display().to_string(), text)(error.span);
    finding
}

pub fn check_calls(
    tests: &[TestDecl],
    app: &Path,
    mode: CompileMode,
    plan: Option<&Plan>,
) -> Result<(), String> {
    let compiled = std::cell::LazyCell::new(|| {
        (mode.compile_ported(&entry(app))).map_err(|error| error.to_string())
    });
    let plan = || -> Result<&Plan, String> {
        match plan {
            Some(plan) => Ok(plan),
            None => compiled.as_ref().map(test_plan).map_err(Clone::clone),
        }
    };
    let steps = tests.iter().flat_map(|test| &test.steps);
    for step in steps.flat_map(|step| match step {
        Step::Burst { steps, .. } => steps,
        step => std::slice::from_ref(step),
    }) {
        if let Step::Emit {
            target,
            event,
            payload,
            span,
            ..
        } = step
        {
            emit::admit(plan()?, target, event, payload.as_deref())
                .map_err(|why| format!("{span}: {why}"))?;
            continue;
        }
        if named_call(step).is_some() {
            let plan = plan()?;
            if let Some((span, source, json)) = host_answer(step) {
                if (plan.resources.iter()).any(|row| plan.str(row.source) == source) {
                    if exact_core_plan::host_facts::admits_answer(plan, source, json) {
                        continue;
                    }
                    let but = if source == ACTIVITIES {
                        " except `linked`"
                    } else {
                        ""
                    };
                    return Err(format!("{span}: answer source {source:?} needs every field that the app declares{but}, with its type"));
                }
            }
            let modules = crate::test_faults::module_calls(plan);
            if let Some((span, why)) = undeclared_call(std::slice::from_ref(step), plan, modules) {
                let on = crate::test_faults::platforms_with_call(step, app);
                return Err(format!("{span}: {why}{on}"));
            }
        }
    }
    Ok(())
}

const ACTIVITIES: &str = "exactActivities";

/// The source and the JSON of a step that gives what the host knows of the app's Live Activities
/// or placed widgets.
pub(crate) fn host_answer(step: &Step) -> Option<(Span, &str, &str)> {
    match step {
        Step::AnswerCall { source, body, span }
            if [ACTIVITIES, exact_plan::PLACED_WIDGETS].contains(&source.as_str()) =>
        {
            Some((*span, source, body))
        }
        _ => None,
    }
}

/// The statement and the source of a step that names a call.
fn named_call(step: &Step) -> Option<(&str, &String)> {
    Some(match step {
        Step::FailCall { source, .. } => ("fail call", source),
        Step::AnswerCall { source, .. } => ("answer call", source),
        Step::DeferCall { source, .. } => ("defer call", source),
        Step::ReleaseCall { source, .. } => ("release call", source),
        _ => return None,
    })
}

/// The first step that names a call of no source of the app.
pub(crate) fn undeclared_call(
    steps: &[Step],
    plan: &Plan,
    modules: impl Iterator<Item = String>,
) -> Option<(Span, String)> {
    let declared: Vec<_> = (exact_core_plan::app_sources(plan).into_iter())
        .chain(modules)
        .collect();
    let renamed = crate::test_faults::renamed(plan);
    steps.iter().find_map(|step| {
        let (statement, source) = named_call(step)?;
        let name = renamed.get(source.as_str()).copied().unwrap_or(source);
        if declared.iter().any(|known| known == name) {
            return None;
        }
        if let Step::AnswerCall { body, .. } = step {
            if let Some(row) = crate::state::streams::local_streams(plan)
                .find(|row| plan.str(row.source) == name)
            {
                let resource = plan.str(row.name);
                return Some((
                    step.span(),
                    format!("{source:?} is a stream. Use `answer events {resource:?} with [at 0 {body}]`."),
                ));
            }
        }
        let exported = |name: &String| {
            let mut names = renamed.iter().filter(|(_, planned)| *planned == name);
            names
                .next()
                .map_or(name.clone(), |(own, _)| own.to_string())
        };
        let allowed = match declared.as_slice() {
            [] => "none".into(),
            names => names.iter().map(exported).collect::<Vec<_>>().join(", "),
        };
        Some((
            step.span(),
            format!(
            "{statement} names undeclared app source {source:?}; declared app sources: {allowed}"
        ),
        ))
    })
}

pub(crate) type Request = (String, String, Vec<u8>);
type CaseResult<T> = Result<(T, Vec<String>), (Span, String)>;

#[derive(Debug, Default)]
pub struct TestResult {
    pub unknown: Option<(Span, String)>,
    pub assertions: Vec<(Span, String)>,
    pub failures: Vec<(Span, String)>,
    pub hits: Vec<Hit>,
    pub carrier_asks: usize,
    pub held_sends: BTreeMap<u32, BTreeMap<String, usize>>,
    /// Preserve exact request bytes for replay, including non-UTF-8 bodies.
    pub request_mismatches: Vec<(u32, Vec<Request>)>,
    pub turns: Vec<Recorded>,
    pub checkpoint: Option<String>,
    pub(crate) watch: unarranged::Unarranged,
}

pub fn messages(found: Vec<(Span, String)>) -> Vec<String> {
    found.into_iter().map(|(_, why)| why).collect()
}

/// A hostless replay cannot substitute a press for a hit test or a transfer.
pub fn host_requirement(test: &TestDecl) -> Option<String> {
    host_requirement_at(test).map(|(_, reason)| reason)
}

pub(crate) fn host_requirement_at(test: &TestDecl) -> Option<(Span, String)> {
    if !test.hosts.is_empty() {
        let hosts = test.hosts.join(", ");
        return test
            .steps
            .iter()
            .find_map(|step| Some((step.span(), step.host_refusal(&hosts)?)))
            .or_else(|| Some((test.span, format!("requires a host from {hosts}"))));
    }
    test.steps.iter().find_map(|step| {
        let input = match step {
            Step::Tap {
                form, modifiers, ..
            }
            | Step::TapRefusal {
                form, modifiers, ..
            } => tap_requirement(form, modifiers)?,
            Step::ScreenshotRegion { .. } => {
                "a screenshot comparison. Run `exact test web` or `exact test windows`"
            }
            Step::Key {
                phase, duration, ..
            } if phase.is_some() || duration.is_some() => "a key phase or held key",
            Step::Drag {
                to: None,
                into: None,
                mouse: false,
                path,
                during,
                ..
            } if path.is_empty() && during.is_empty() => return None,
            Step::Drag { .. } => "a drag",
            _ => return None,
        };
        let span = step.span();
        Some((
            span,
            format!("line {} requires a host for {input}", span.line),
        ))
    })
}

fn tap_requirement(form: &TapForm, modifiers: &str) -> Option<&'static str> {
    if !modifiers.is_empty() {
        return Some("a modified press");
    }
    Some(match form {
        TapForm::Press | TapForm::Contextmenu | TapForm::Action(_) => return None,
        TapForm::PressAt(..) => "a press at a point",
        TapForm::Hover => "pointer hover",
        TapForm::Dblclick => "a double click",
        TapForm::DragEnter(_) => "drag entry",
        TapForm::Drop { .. } => "a drop",
        TapForm::Into(_) => "a keyed row reveal",
        TapForm::Pinch { .. } => "a pinch",
        TapForm::Wheel { .. } => "wheel input",
        TapForm::History(_) => "browser history navigation",
        TapForm::MediaSession { .. } => "a media session action",
    })
}

pub fn run<T>(
    app: &Path,
    carrying: Carrying,
    test: &TestDecl,
    mode: CompileMode,
    read: impl FnOnce(&mut Client, TestResult) -> Result<T, String>,
) -> Result<(T, Vec<String>), String> {
    TestApp::new(app, &carrying)
        .run(test, mode, read)
        .map_err(|(_, why)| why)
}

#[derive(Clone)]
pub(super) struct Case {
    pub(super) faults: Faults,
    pub(super) settings: Option<Arc<Settings>>,
    pub(super) clock: Option<(WallTime, String)>,
    pub(super) locale: Option<String>,
}

impl Case {
    pub(super) fn prepare(
        self,
        app: &AppPlan,
        launch: &[Step],
        platform: Option<&str>,
    ) -> Result<Self, String> {
        let mut table = self.faults.lock();
        let plan = match app {
            AppPlan::Ordinary(plan, map) => {
                table.prepare_streams(plan, map)?;
                plan
            }
            AppPlan::Collection(app) => app.plan(),
        };
        let zone = self.clock.as_ref().map_or("UTC", |(_, name)| name.as_str());
        table.time_zone = Some(Arc::new(
            tzdb::tz_by_name(zone).ok_or_else(|| format!("unknown time zone {zone:?}"))?,
        ));
        table.before_data = launch.iter().any(|s| matches!(s, Step::BeforeData { .. }));
        let opening = table.active_step;
        for step in launch {
            if let Step::StoredSecret { name, value, span } = step {
                table.active_step = *span;
                table.secrets.seed(name, &value.0);
                continue;
            }
            let Step::Stored { name, value, span } = step else {
                continue;
            };
            table.active_step = *span;
            let at = format!("{span}: stored {name}");
            let text = stored(plan, name, value, &at)?;
            let restored = launch::restored(plan, name);
            if restored {
                if let Some(why) = launch::starts_empty(plan, platform) {
                    return Err(format!("{at} {why}"));
                }
            }
            let store = self
                .settings
                .as_ref()
                .expect("a stored step creates a store");
            store.seed(name, text, restored.then_some(at));
        }
        table.active_step = opening;
        table.prepare_calls(plan)?;
        drop(table);
        Ok(self)
    }
}

pub(super) fn reloads(test: &TestDecl) -> bool {
    test.steps.iter().any(|s| matches!(s, Step::Reload { .. }))
}

fn recorded(client: &Client, range: Range) -> Result<Vec<Recorded>, String> {
    match call(client, Op::Record(range))? {
        Answer::Record(record) => Ok(record),
        _ => Err("the session did not return the test record".into()),
    }
}

fn run_case<T>(
    app: TestApp<'_>,
    test: &TestDecl,
    mode: CompileMode,
    faults: &Faults,
    read: impl FnOnce(&mut Client, TestResult) -> Result<T, String>,
) -> Result<(T, Vec<String>), String> {
    let lines @ (initial, _) = Step::split_launch(&test.steps);
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let at_line = |(span, why): (Span, String)| {
        faults.lock().active_step = span;
        why
    };
    let settings = reloads(test) || initial.iter().any(|s| matches!(s, Step::Stored { .. }));
    let mut case = Case {
        faults: faults.clone(),
        settings: settings.then(|| Arc::new(Settings::new(mode.platform()))),
        clock: launch::time(initial).map_err(&at_line)?,
        locale: launch::locale(initial).map_err(&at_line)?,
    };
    let mut warnings = Vec::new();
    let mut close = |handle: crate::Handle| -> Result<(), String> {
        let ended =
            crate::close_client(&Client::local(&handle)).map_err(|refusal| refusal.message)?;
        handle.join();
        warnings.extend(crate::after_close(Ok(()), Ok(ended))?.1);
        Ok(())
    };
    let mut handle = None;
    let mut launch = |setup: &[Step], elapsed: f64| {
        if elapsed > 0. {
            let (epoch, zone) = case.clock.as_ref().map_or((0., "UTC"), |(time, zone)| {
                (time.epoch_at_zero, zone.as_str())
            });
            case.clock = Some(launch::wall_time(epoch + elapsed, zone)?);
        }
        if let Some(previous) = handle.take() {
            close(previous)?;
        }
        let started = app.start(dir.path(), mode, Some((case.clone(), setup)))?;
        let Started::New(session) = started else {
            return Err("a session already answered at a fresh test directory".into());
        };
        let client = Client::local(&session);
        handle = Some(session);
        Ok(client)
    };
    let mut client = launch(initial, 0.)?;
    let mut result = TestResult::default();
    let restart = |elapsed| launch(&[], elapsed);
    let steps = run_lines(&mut client, lines, faults, &app, &mut result, restart);
    let Some(handle) = handle else {
        return Err(steps.expect_err("only a failed reload leaves no live session"));
    };
    // Only `expect no failures` needs an app whose failures can be read.
    let _ = result.watch.observe(&client, faults);
    {
        let mut table = faults.lock();
        if let Some(command) = &table.unpresented_command {
            let reason = format!(
                "line {} requested `{command}`. Run this interaction with a native presenter.",
                table.active_step.line
            );
            result.unknown = Some((table.active_step, reason));
        } else {
            // A rule can be unused only because the test stopped before the step that uses it.
            if result.unknown.is_none() {
                result.failures = table.unmet();
            }
            if let Err(why) = steps {
                table.error(why);
            }
        }
        result.failures.append(&mut table.errors);
        result.hits = std::mem::take(&mut table.hits);
        result.carrier_asks = table.carrier_asks;
        table.active_step = test.span;
    }
    let result = read(&mut client, result);
    let closed = close(handle);
    let value = result?;
    closed?;
    Ok((value, warnings))
}

pub(crate) fn authored_test_ids(app: &Path, platform: Option<&str>) -> Vec<String> {
    let Ok(sources) = crate::authored::Sources::read(app, platform) else {
        return Vec::new();
    };
    let mut ids = std::collections::BTreeSet::new();
    for (_, _, text) in sources.contracts() {
        let Some(parsed) = text.and_then(|text| contract_syntax::parse(text).ok()) else {
            continue;
        };
        for (_, attr) in crate::authored::test_ids(&parsed) {
            if let contract_syntax::Expr::Str(s, _) = &attr.value {
                ids.insert(s.clone());
            }
        }
    }
    ids.into_iter().collect()
}

/// Why a node was not found: a source names it but it is not mounted, or it is misspelt.
pub(crate) fn missing_hint(target: &str, known: &[String]) -> String {
    if known.iter().any(|id| id == target) {
        return " (the source has it; it is not on screen at this step)".into();
    }
    if let Some(id) = known.iter().find(|id| id.eq_ignore_ascii_case(target)) {
        return format!(" (did you mean {id:?}?)");
    }
    let lower = target.to_ascii_lowercase();
    let limit = (target.chars().count() / 3).max(2);
    known
        .iter()
        .filter_map(|id| {
            let d = contract_syntax::edit_distance(&lower, &id.to_ascii_lowercase());
            (d <= limit).then_some((d, id))
        })
        .min_by_key(|(d, _)| *d)
        .map(|(_, id)| format!(" (did you mean {id:?}?)"))
        .unwrap_or_default()
}

/// The file that a test names, if it is inside `root`, which is canonical.
pub(crate) fn fixture(root: &Path, path: &str) -> Option<std::path::PathBuf> {
    if path.contains([':', '\\', '\0']) || path.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return None;
    }
    let file = root.join(path).canonicalize().ok()?;
    (file.starts_with(root) && file.is_file()).then_some(file)
}

pub(crate) fn photo<'a>(root: &Path, path: &'a str) -> Option<(&'a str, &'static str, u64)> {
    let meta = fixture(root, path)?.metadata().ok()?;
    let name = Path::new(path).file_name()?.to_str()?;
    let ext = Path::new(name).extension()?.to_str()?;
    let mime = match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => return None,
    };
    (meta.len() > 0).then_some((name, mime, meta.len()))
}

/// The steps shared by the authored test runner and the verifier's replays.
pub fn run_step(client: &Client, step: &Step) -> Result<(), String> {
    input::run(client, step, None, None, false, |_| String::new())
}

fn drive(
    client: &Client,
    step: &Step,
    case: Option<(&Path, &mut TestResult)>,
    faults: Option<&Faults>,
    wait: bool,
) -> Result<(), String> {
    let require = |target: &str, kind: &str| {
        find(client, target)?.ok_or_else(|| format!("the Contract test found no {kind} {target:?}"))
    };
    let event = match step {
        Step::Pick {
            target,
            paths,
            failed,
            ..
        } => {
            let node = require(target, "file input")?;
            let (root, _) = case.ok_or("pick needs a test file")?;
            let root = root.canonicalize().map_err(|err| err.to_string())?;
            let batch = step.span().line;
            let mut rows = Vec::new();
            for (i, path) in paths.iter().enumerate() {
                let (name, mime, size) = photo(&root, path).ok_or_else(|| {
                    format!("invalid fixture {path:?}, choose a nonempty JPEG or PNG under the test directory")
                })?;
                let handle = format!("app:/tmp/picked/{batch}/{i}");
                rows.push(format!("{handle}\0{name}\0{mime}\0{size}"));
                if let (Some(faults), Some(file)) = (faults, fixture(&root, path)) {
                    faults.lock().picked.insert(handle, file);
                }
            }
            let wire = (*failed || !rows.is_empty()).then(|| rows.join("\0"));
            Event::Pick { node, wire }
        }
        Step::At { location, .. } => return open(client, location, false),
        Step::KeyboardHeight { points, .. } => Event::KeyboardHeight {
            points: points.map(|n| n as f32),
        },
        Step::Resize { width, height, .. } => {
            return resize(client, size(*width, *height), None, Fold::default())
        }
        Step::Prefer { .. } | Step::AnswerCall { .. } => {
            configure(client, step)?;
            return settle(client);
        }
        Step::Tap {
            form,
            target,
            modifiers,
            ..
        }
        | Step::TapRefusal {
            form,
            target,
            modifiers,
            ..
        } if tap_requirement(form, modifiers).is_none() => {
            if *form == TapForm::Contextmenu {
                let node = require(target, "context target")?;
                Event::ContextMenu { node }
            } else {
                let node = match find(client, target)? {
                    Some(node) => node,
                    None => named(client, target)?,
                };
                if let TapForm::Action(name) = form {
                    let (button, disabled) = action(client, node, target, name)?;
                    if !disabled {
                        return input::post(client, step, Event::Press { node: button }, wait);
                    }
                    return match step {
                        Step::TapRefusal { .. } => settle(client),
                        _ => Err(disabled_action(target, name)),
                    };
                }
                Event::Press { node }
            }
        }
        Step::Clipboard {
            target, edit, text, ..
        } if edit == "paste" => Event::Paste {
            node: require(target, "field")?,
            text: text.clone(),
        },
        Step::Key {
            target,
            key,
            phase: None,
            duration: None,
            ..
        } => {
            let node = require(target, "key target")?;
            if key == "Enter" {
                Event::Enter { node }
            } else {
                Event::Key {
                    node,
                    key: key.clone(),
                }
            }
        }
        Step::Type {
            target,
            text,
            append,
            ..
        }
        | Step::TypeRefusal {
            target,
            text,
            append,
            ..
        } => {
            let node = require(target, "field")?;
            let text = if *append {
                let current = read_text(client, node, target)?;
                format!("{current}{text}")
            } else {
                text.clone()
            };
            Event::Text { node, text }
        }
        Step::Emit {
            target,
            event,
            payload,
            ..
        } => {
            let node = require(target, "view")?;
            Event::View(emit::mounted(client, node, target, event, payload)??)
        }
        Step::Back { .. } => Event::Back,
        Step::Clock { arg, .. } if arg == "data" => return settle(client),
        Step::Clock { arg, span } if arg == "settle" => {
            let held = clock::settle(client)?;
            if let Some((_, result)) = case.filter(|_| !held.is_empty()) {
                result.held_sends.insert(span.line, held);
            }
            return Ok(());
        }
        Step::DeferSend { slot, .. } | Step::ReleaseSend { slot, .. } => {
            let defer = matches!(step, Step::DeferSend { .. });
            let op = Op::TestSend {
                slot: slot.clone(),
                defer,
            };
            if !matches!(call(client, op)?, Answer::Verdict(Verdict::Accepted)) {
                return Err(format!("The session refused {} for {slot}", step.kind()));
            }
            return if defer { Ok(()) } else { settle(client) };
        }
        Step::Clock { arg, .. } if arg.starts_with("until ") => {
            return clock::until(client, arg);
        }
        Step::Clock { arg, .. } if arg == "held" || arg.starts_with("held ") => {
            return Err("the hostless test cannot wait for held requests with `clock held`".into());
        }
        Step::Clock { arg, .. } if !arg.starts_with('+') => {
            return Err(format!("the hostless test cannot seek to `clock {arg}`. Advance by an interval with `clock +N`."));
        }
        Step::Clock { arg, .. } => {
            let (ms, real) =
                interval(arg).ok_or("the test needs a finite nonnegative clock advance")?;
            if real {
                pass_real(client, ms)?;
            } else {
                advance(client, TestClock::Advance(ms))?;
            }
            return settle(client);
        }
        Step::BeforeData { .. } => return Ok(()),
        _ => return Err(format!("the hostless test cannot run {}", step.kind())),
    };
    input::post(client, step, event, wait)
}

fn advance(client: &Client, mut step: TestClock) -> Result<(), String> {
    loop {
        let Answer::TestClock(result) = call(client, Op::TestClock(step))? else {
            return Err("the session did not answer the clock advance".into());
        };
        let Some(next) = result? else { return Ok(()) };
        settle(client)?;
        step = next;
    }
}

/// The interval of a `clock +N` or `clock +N real` argument, spelled as the parser writes
/// it, and whether real time passes with it.
pub(crate) fn interval(arg: &str) -> Option<(f64, bool)> {
    let number = arg.strip_prefix('+')?;
    let (number, real) = (number.strip_suffix(" real")).map_or((number, false), |n| (n, true));
    let ms = number.parse::<f64>().ok()?;
    // The leading `+` is the only sign: `parse` alone would take a second.
    (!number.starts_with(['+', '-']) && ms.is_finite() && ms >= 0.).then_some((ms, real))
}

/// How far the clock moves at a time while real time passes with it.
const REAL_SLICE_MS: f64 = 50.;

/// `clock +N real`: `ms` of real time pass with the clock moving beside it, so a timer fires
/// about when a wall clock would fire it and work on real time, such as an app module's
/// reply, lands during the rest of the wait. The clock moves by the same slices on every
/// machine, which sum to `ms`, so the journal replays as `clock +N` steps; only the wait
/// before each slice depends on the machine.
fn pass_real(client: &Client, ms: f64) -> Result<(), String> {
    let longest = crate::api::LONGEST_WAIT_MS;
    if ms > longest as f64 {
        return Err(format!(
            "the test's real wait of {ms} ms is over {longest} ms"
        ));
    }
    let started = std::time::Instant::now();
    let mut passed = 0.;
    loop {
        let slice = REAL_SLICE_MS.min(ms - passed);
        let due = (passed + slice) / 1000. - started.elapsed().as_secs_f64();
        // A slice already due has no wait, and a negative interval is no duration.
        if let Ok(wait) = std::time::Duration::try_from_secs_f64(due) {
            std::thread::sleep(wait);
        }
        advance(client, TestClock::RealSlice(slice))?;
        passed += slice;
        if passed >= ms {
            return Ok(());
        }
    }
}

pub fn settle(client: &Client) -> Result<(), String> {
    wait(client, Until::TestData, 30_000)
}

fn wait(client: &Client, until: Until, within_ms: u64) -> Result<(), String> {
    let wait = Op::Wait {
        until,
        within_ms,
        host: None,
    };
    match call(client, wait)? {
        Answer::Held(_) => Ok(()),
        _ => Err("the session did not answer the wait".into()),
    }
}

#[cfg(test)]
#[path = "test_driver_tests.rs"]
mod tests;
