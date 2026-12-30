//! One development publication per app. Each case opens in an isolated browser context.
use super::*;
use crate::hosts::journal::TestJournal;
use crate::state::{account_change, CALL};
use crate::test_driver::{
    authored_test_ids,
    clock::{unsettled, SETTLE_ROUNDS},
    expect,
    fetch::{mismatch, selector},
    interval, launch as launching,
    layout::Layouts,
    missing_hint,
    secrets::Secrets,
    unarranged::Unarranged,
    undeclared_call, Request as Issued, TestResult,
};
use crate::test_faults::{
    browser_calls, renamed, sends, DeferredReplies, DeferredSends, Faults, Hit, Release, SUBJECT,
};
use contract_syntax::{Span, Step, StreamEvent, TestDecl};
use exact_diag::Severity;
use exact_engine_api::{CallFailure, CapabilityInfo, FailureKind, Reply, Ticket, Work};
use exact_js_value::Shape;
pub use exact_plan::Plan;
use exact_session_host::Host;
use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use test_files::Case;

mod checks;
mod gestures;

/// Enough for a page that asks again after each reply, which would never come to rest.
const REQUESTS_PER_STEP: usize = 1000;

enum Action<'a> {
    Open(&'a str),
    /// Sets the replies to later requests.
    Reply(&'a Step),
    /// Holds the replies to later requests, or delivers those it held.
    Defer(&'a Step),
    Requests(&'a Step),
    Clock(&'a str),
    Reload(&'a str),
    Resize(f64, f64),
    Check(&'a Step),
    Input(Record, String),
    /// Input that the page's helper sends to the browser in several events.
    Gesture(gestures::Gesture<'a>),
    /// Whether the inputs that follow share one wait for replies, or have sent it all.
    Burst(bool),
    Text(&'a str, &'a str),
    Tree(&'a str, bool),
    Screenshot(&'a str, [u32; 4], &'a str, Option<u8>),
}

pub trait Browser: Host {
    fn plan(&self) -> Result<&Plan, String>;
    /// The resources of the page that read a stream declared in `event_streams`.
    fn streams(&self) -> &[String];
    /// The storage key of a persisted state, whether it belongs to the window, and its text.
    fn stored(&self, name: &str, value: &str) -> Result<(String, bool, String), Problem>;
    fn configure(&mut self, launch: &Value) -> Result<(), Unset>;
    /// Put a record to the page's own helper: a check, a move of the clock, a resize or a reload.
    fn ask(&mut self, record: &Value) -> Result<Value, String>;
    /// The oldest request the case has not read. With `rest`, wait for the page to settle first.
    fn next_request(&mut self, rest: bool) -> Result<Option<PageRequest>, String>;
    /// Give the page a reply and wait until the app has it. `false` if the app no longer waits.
    fn answer(&mut self, ticket: Ticket, reply: &Reply) -> Result<bool, String>;
    fn call(&mut self, ticket: Ticket, step: CallStep) -> Result<(), String>;
    /// The requests that the app still waits for.
    fn live(&mut self) -> Result<Vec<Ticket>, String>;
}

/// What the page does with a call that waits.
pub enum CallStep<'a> {
    /// Run its own function and keep the result.
    Run,
    /// Give the app that result.
    Own,
    Value(Value),
    Failure(&'a CallFailure),
}

/// A request that the app made and the browser has not sent, or a call whose function has not run.
/// A call has the method `call`, and its URL is the name of the source.
pub struct PageRequest {
    pub work: Work<CapabilityInfo>,
    /// The app still waits for the reply.
    pub live: bool,
    /// Asks for a stream, which `answer fetch` cannot give. Holds the index of the resource that
    /// reads it, or nothing for a socket that `app.ts` opens itself.
    pub stream: Option<Option<usize>>,
    /// A package call that `app.ts` makes, which no deferral holds.
    pub imported: bool,
    /// A `fetch` in the page that the app has no record of, and whether a function of `app.ts` was
    /// running. `None` for a request or call of the app.
    pub awaited: Option<bool>,
}

/// Why a case has no page. `setting` is the `Step::kind` of the launch line that the browser refused.
pub struct Unset {
    pub setting: Option<String>,
    pub why: String,
}
impl From<String> for Unset {
    fn from(why: String) -> Self {
        Self { setting: None, why }
    }
}

/// Why a host could not publish an app.
#[derive(Debug)]
pub enum Unpublished {
    /// The build refuses the app.
    Refused(Vec<Diagnostic>),
    Failed(String),
}
impl<T: Into<String>> From<T> for Unpublished {
    fn from(why: T) -> Self {
        Self::Failed(why.into())
    }
}
/// One line for each error, with its place.
impl std::fmt::Display for Unpublished {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let findings = match self {
            Self::Refused(findings) => findings,
            Self::Failed(why) => return f.write_str(why),
        };
        f.write_str("The web build refused the app.")?;
        for finding in findings.iter().filter(|f| f.severity == Severity::Error) {
            f.write_str("\n")?;
            if let Some(at) = &finding.range {
                write!(f, "{}:{}:{}: ", at.file, at.line, at.column)?;
            }
            write!(f, "[{}] {}", finding.id, finding.message)?;
        }
        Ok(())
    }
}

pub type Publish<'a> = dyn Fn(&Path, &Path) -> Result<Box<dyn Browser>, Unpublished> + 'a;

#[derive(Default)]
struct Row {
    inputs: Vec<String>,
    result: TestResult,
}

type Error = (Span, String);

/// The action of a step that sends input. `None` for any other step.
fn input<'a>(step: &'a Step, root: &Path) -> Option<Result<Action<'a>, String>> {
    let (record, name) = match step {
        Step::Key {
            target,
            key,
            phase: None,
            duration: None,
            ..
        } if key == "Enter" => (Record::Enter(target.clone()), format!("enter {target}")),
        _ => match super::platform_input(step) {
            Some(input) => input,
            None => return Some(gestures::read(step, root)?.map(Action::Gesture)),
        },
    };
    Some(Ok(Action::Input(record, name)))
}

/// The refusal of a step that no browser test runs.
fn unsupported(source: &str, step: &Step) -> Error {
    let span = step.span();
    let line = source.lines().nth(span.line as usize - 1);
    let line = line.unwrap_or(step.kind()).trim();
    let mut why = format!("web tests do not support `{line}`");
    if matches!(
        step,
        Step::Emit { .. }
            | Step::ReleaseEmit { .. }
            | Step::Prefer { .. }
            | Step::AnswerSocket { .. }
            | Step::ExpectSocket { .. }
            | Step::ExpectSound { .. }
    ) {
        why.push_str(". Run this test with `exact test` without a host, from a file of its own that `exact test web` does not name.");
    }
    (span, why)
}

/// Whether the page of a test can open with this preference.
fn opens_with(preference: &str) -> bool {
    matches!(
        preference,
        "prefers-color-scheme" | "prefers-reduced-motion" | "pointer" | "permission.notifications"
    )
}

fn preflight<'a>(
    source: &str,
    test: &'a TestDecl,
    root: &Path,
) -> Result<Vec<(Span, Action<'a>)>, Error> {
    let setup = |why| (test.span, why);
    if !test.hosts.is_empty() && !test.hosts.iter().any(|h| h == "web") {
        return Err(setup(format!(
            "requires a host from {}",
            test.hosts.join(", ")
        )));
    }
    let (launch, _) = Step::split_launch(&test.steps);
    let mut open = (test.span, Action::Open("/"));
    let mut opening = 0;
    let mut steps = Vec::new();
    for (index, step) in test.steps.iter().enumerate() {
        let action = match step {
            Step::At { location, span } => {
                open = (*span, Action::Open(location));
                continue;
            }
            Step::AnswerEvents { .. }
            | Step::AnswerFetch { .. }
            | Step::FailFetch { .. }
            | Step::PassFetch { .. }
            | Step::AnswerCall { .. }
            | Step::FailCall { .. } => Action::Reply(step),
            Step::DeferSend { .. }
            | Step::ReleaseSend { .. }
            | Step::DeferFetch { .. }
            | Step::ReleaseFetch { .. }
            | Step::DeferCall { .. }
            | Step::ReleaseCall { .. } => Action::Defer(step),
            Step::Clock { arg, .. } if clock(arg).is_some() => Action::Clock(arg),
            Step::Reload { .. } => Action::Reload("/"),
            Step::Resize { width, height, .. } => Action::Resize(*width, *height),
            Step::ExpectState { .. }
            | Step::ExpectSent { .. }
            | Step::RememberLayout { .. }
            | Step::ExpectLayout { .. }
            | Step::ExpectName { .. }
            | Step::ExpectFocused { .. }
            | Step::ExpectDisabled { .. }
            | Step::ExpectRefusal { .. }
            | Step::ExpectNoFailures { .. } => Action::Check(step),
            Step::ExpectFetch { .. }
            | Step::ExpectRequest { .. }
            | Step::ExpectNoRequests { .. } => Action::Requests(step),
            Step::Size { .. }
            | Step::BeforeData { .. }
            | Step::Epoch { .. }
            | Step::TimeZone { .. }
            | Step::Locale { .. }
            | Step::Stored { .. } => continue,
            Step::Prefer { name, .. } if index < launch.len() && opens_with(name) => continue,
            Step::Burst { steps: inputs, .. } => {
                steps.push((step.span(), Action::Burst(true)));
                for step in inputs {
                    let action = input(step, root).ok_or_else(|| unsupported(source, step))?;
                    steps.push((step.span(), action.map_err(|why| (step.span(), why))?));
                }
                Action::Burst(false)
            }
            Step::ExpectText { target, value, .. } => Action::Text(target, value),
            Step::ExpectTree {
                target, present, ..
            } => Action::Tree(target, *present),
            Step::ScreenshotRegion {
                target,
                rect,
                name,
                within,
                ..
            } => Action::Screenshot(target, *rect, name, *within),
            _ => {
                let span = step.span();
                if let Some(action) = input(step, root) {
                    steps.push((span, action.map_err(|why| (span, why))?));
                    continue;
                }
                if let Some(why) = step.host_refusal("web") {
                    return Err((span, why));
                }
                if let Step::Prefer { name, value, .. } = step {
                    if opens_with(name) {
                        return Err((span, format!("`prefer {name} {value}` sets how the page opens. Move it to the launch lines, above the first input, check or other step of the test.")));
                    }
                }
                return Err(unsupported(source, step));
            }
        };
        steps.push((step.span(), action));
        if index < launch.len() {
            opening = steps.len();
        }
    }
    if let (_, Action::Open(url)) = open {
        for (_, action) in &mut steps {
            if let Action::Reload(at) = action {
                *at = url;
            }
        }
    }
    steps.insert(opening, open);
    Ok(steps)
}

/// A move of the test clock.
enum Move {
    Data,
    Settle,
    By(f64),
}

/// `None` for the moves that need real time.
fn clock(arg: &str) -> Option<Move> {
    match arg {
        "data" => Some(Move::Data),
        "settle" => Some(Move::Settle),
        _ => match interval(arg)? {
            (ms, false) => Some(Move::By(ms)),
            _ => None,
        },
    }
}

/// A request of the page and its reply. A call without one has the result of its own function.
type Answered = (Work<CapabilityInfo>, Option<Reply>);

/// The replies that one case sets, and the requests its page made since the last input.
struct Requests {
    faults: Faults,
    batch: Vec<Issued>,
    /// What waits for the end of `before data`.
    held: Vec<Answered>,
    replies: DeferredReplies<Answered>,
    sends: DeferredSends<Answered>,
    streams: Streams,
    watch: Unarranged,
    /// A `burst` sends its inputs before any reply lands.
    burst: bool,
    /// The checks of a drag that failed while the pointer was down.
    missed: Vec<Error>,
}

impl Requests {
    fn new(test: &TestDecl, root: &Path) -> Self {
        let faults = Faults::watching(test);
        faults.lock().fixtures = root.into();
        faults.lock().before_data =
            (test.steps.iter()).any(|s| matches!(s, Step::BeforeData { .. }));
        Self {
            faults,
            batch: Vec::new(),
            held: Vec::new(),
            replies: Default::default(),
            sends: Default::default(),
            streams: Default::default(),
            watch: Default::default(),
            burst: false,
            missed: Vec::new(),
        }
    }

    /// Reply to each request in order, including those that a reply leads to.
    fn serve(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        mut rest: bool,
    ) -> Result<(), Problem> {
        if self.burst {
            return Ok(());
        }
        for _ in 0..REQUESTS_PER_STEP {
            let found = browser.next_request(rest);
            let Some(request) = found.map_err(|e| Problem::browser("requests", e))? else {
                return Ok(());
            };
            rest = true;
            let work = request.work;
            let call = work.method == CALL;
            let mut table = self.faults.lock();
            let reply = match request.awaited.filter(|_| request.live) {
                None => None,
                // The page itself loads a file, such as a sound, or `app.ts` asks while it loads.
                Some(false) if !table.replies_to(&work) => {
                    let skip = json!({"skip_request": work.capability.ticket});
                    let skipped = browser.ask(&skip);
                    skipped.map_err(|e| Problem::browser("requests", e))?;
                    continue;
                }
                Some(_) => {
                    let scripted = table.scripted(&work);
                    // The function fails as it would on a lost connection.
                    Some(scripted.unwrap_or_else(|| Reply::Failed {
                        kind: FailureKind::Network,
                        message: table.missing_reply(&work),
                    }))
                }
            };
            if !call {
                self.batch
                    .push((work.method.clone(), work.url.clone(), work.body.clone()));
            }
            if reply.is_some() {
                drop(table);
                self.pass(browser, journal, (work, reply))?;
                continue;
            }
            if request.stream.is_some() || !request.live {
                table.observe_fetch(&work);
                let held = table.before_data;
                drop(table);
                if let Some(index) = request.stream.flatten().filter(|_| request.live) {
                    self.streams
                        .open(browser, work.capability.ticket, index, held)?;
                }
                continue;
            }
            let release = match call {
                true => Release::Call(&work.url),
                false => Release::Fetch(&work),
            };
            let mut given = None;
            let found = table.deliver(release, work.capability.ticket, |reply, _| {
                given = Some(reply);
                Ok(None)
            });
            drop(table);
            if call && !found {
                call_step(browser, &work, CallStep::Run)?;
            } else if given.is_none() {
                continue;
            }
            match request.imported {
                true => self.land(browser, journal, (work, given))?,
                false => self.pass(browser, journal, (work, given))?,
            }
        }
        Err(Problem::Incomplete(format!(
            "The app made {REQUESTS_PER_STEP} requests in one step and still asks for more"
        )))
    }

    /// Give the page a reply, unless `before data` or a deferral holds it.
    fn pass(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        (work, reply): Answered,
    ) -> Result<(), Problem> {
        // The page asks for its session even if the app reads no account.
        let data = reply.is_some() || work.url != "exactAccount";
        if data && self.faults.lock().before_data {
            self.held.push((work, reply));
            return Ok(());
        }
        if let Some(held) = self.replies.matching(&work) {
            held.push((work, reply));
            let met = self.replies.take_met();
            self.faults.lock().held_replies(met);
            return Ok(());
        }
        self.land(browser, journal, (work, reply))
    }

    fn land(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        (work, reply): Answered,
    ) -> Result<(), Problem> {
        if let Some(held) = self.sends.replies(&work.target) {
            held.push((work, reply));
            return Ok(());
        }
        if let Some(reply) = give(browser, &work, reply)? {
            journal.answered(work.capability.ticket, reply.clone());
            let plan = browser.plan().ok();
            let change = plan.and_then(|plan| account_change(plan, &work.url, &reply));
            let mut table = self.faults.lock();
            table.follow_account(change);
            table.hits.push(Hit { work, reply });
        }
        Ok(())
    }

    /// The first input or clock step ends `before data`. The app then gets the held replies.
    fn release(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
    ) -> Result<(), Problem> {
        if self.burst || !std::mem::take(&mut self.faults.lock().before_data) {
            return Ok(());
        }
        let live = live(browser)?;
        for held in std::mem::take(&mut self.held).into_iter().filter(live) {
            self.pass(browser, journal, held)?;
        }
        self.streams.release(browser)?;
        self.serve(browser, journal, true)
    }

    fn defer(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        step: &Step,
    ) -> Result<(), Problem> {
        use Problem::Failed;
        let live = live(browser)?;
        let held = match step {
            Step::DeferSend { slot, .. } | Step::ReleaseSend { slot, .. } => {
                let plan = browser.plan().map_err(Problem::Incomplete)?;
                sends(plan, slot).map_err(Failed)?;
                if matches!(step, Step::DeferSend { .. }) {
                    return self.sends.defer(slot.clone()).map_err(Failed);
                }
                self.sends.release(slot)
            }
            _ => {
                let (selector, times) = selector(step, &self.faults);
                let Some(times) = times else {
                    self.replies.defer(selector.clone()).map_err(Failed)?;
                    self.faults.lock().defers(selector, step.span());
                    return Ok(());
                };
                self.replies.retain(&live);
                self.replies.release(&selector, times)
            }
        };
        for held in held.map_err(Failed)?.into_iter().filter(live) {
            self.land(browser, journal, held)?;
        }
        self.serve(browser, journal, true)
    }

    /// Run a clock step, and land the replies on the way.
    fn clock(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        by: Move,
    ) -> Result<(), Problem> {
        if let Move::By(ms) = by {
            let Clock { now, .. } = ask_clock(browser, json!("read"))?;
            return self.advance(browser, journal, now, now + ms);
        }
        self.serve(browser, journal, true)?;
        self.release(browser, journal)?;
        if let Move::Data = by {
            return Ok(());
        }
        for round in 0.. {
            let Clock { now, next, .. } = ask_clock(browser, json!("read"))?;
            let Some(next) = next.filter(|at| *at <= now + 1.) else {
                return Ok(());
            };
            if round == SETTLE_ROUNDS {
                break;
            }
            self.advance(browser, journal, now, next)?;
        }
        Err(Problem::Failed(unsettled()))
    }

    /// Go from deadline to deadline, so that a reply lands before time passes it.
    fn advance(
        &mut self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        mut now: f64,
        until: f64,
    ) -> Result<(), Problem> {
        // A stream that waits for its first events has them at their times within this step.
        self.streams.release(browser)?;
        let mut fired = 0;
        loop {
            let clock = ask_clock(browser, json!({"until":until,"fired":fired}))?;
            journal.clocked(clock.now - now);
            (now, fired) = (clock.now, clock.fired);
            if let Some(why) = clock.refused {
                return Err(Problem::Failed(why));
            }
            self.serve(browser, journal, true)?;
            self.release(browser, journal)?;
            if clock.done {
                return Ok(());
            }
        }
    }

    /// A reload drops the page's requests, the deferrals and `before data`. The rules and the
    /// counts belong to the whole test.
    fn reload(&mut self) {
        let mut table = self.faults.lock();
        table.failed_call = None;
        table.before_data = false;
        table.answers.clear();
        table.settled.clear();
        self.watch.reload(table.hits.len());
        self.held.clear();
        self.streams.held.clear();
        self.replies = Default::default();
        self.sends = Default::default();
    }

    fn check(&mut self, step: &Step) -> Result<(), Problem> {
        let why = if let Step::ExpectFetch { assertion, .. } = step {
            self.faults.lock().check_fetch(assertion)
        } else {
            let issued = std::mem::take(&mut self.batch);
            let labels = vec![String::new(); issued.len()];
            mismatch(step, &self.faults, &issued, &labels).map_err(Problem::Failed)?
        };
        why.map_or(Ok(()), |why| Err(Problem::Failed(why)))
    }

    /// Put what the replies themselves found before the step that failed.
    fn report(self, finished: bool, result: &mut TestResult) {
        let mut table = self.faults.lock();
        let mut found = if finished { table.unmet() } else { Vec::new() };
        found.append(&mut table.errors);
        found.append(&mut result.failures);
        result.failures = found;
        result.hits = std::mem::take(&mut table.hits);
        result.watch = self.watch;
    }
}

/// The events that `answer events` gives each stream of the page.
#[derive(Default)]
struct Streams {
    /// By resource, as the page takes them: a time, `value`, `close` or `error`, and the text.
    rules: BTreeMap<String, Vec<(u32, &'static str, String)>>,
    /// The resources whose connection a rule breaks.
    broken: BTreeSet<String>,
    /// The streams that opened during `before data`, which holds their events.
    held: Vec<Value>,
}

impl Streams {
    fn arm(
        &mut self,
        browser: &dyn Browser,
        name: &str,
        events: &[(u32, StreamEvent)],
    ) -> Result<(), Problem> {
        if !browser.streams().iter().any(|stream| stream == name) {
            let plan = browser.plan().map_err(Problem::Incomplete)?;
            let mut resources = plan.resources.iter();
            let source = resources.find(|r| plan.str(r.name) == name);
            let module = source.and_then(|r| plan.module_named(plan.str(r.source)));
            return Err(match module.is_some_and(|m| m.live) {
                true => Problem::Incomplete(format!("A browser test runs the module that {name:?} reads, so `answer events` cannot replace its stream. Run this case with `exact test` without a host.")),
                false => Problem::Failed(format!("No stream resource named {name:?}. Use a resource declared in event_streams.")),
            });
        }
        if let Some((_, StreamEvent::Error)) = events.last() {
            self.broken.insert(name.into());
        }
        let events = events.iter().map(|(at, event)| match event {
            StreamEvent::Value(json) => (*at, "value", json.clone()),
            StreamEvent::Close => (*at, "close", String::new()),
            StreamEvent::Error => (*at, "error", String::new()),
        });
        self.rules.insert(name.into(), events.collect());
        Ok(())
    }

    /// Open the stream that the resource asked for, unless no step gives it events.
    fn open(
        &mut self,
        browser: &mut dyn Browser,
        ticket: Ticket,
        index: usize,
        held: bool,
    ) -> Result<(), Problem> {
        let plan = browser.plan().map_err(Problem::Incomplete)?;
        let name = plan.resources.get(index).map(|row| plan.str(row.name));
        if let Some(events) = name.and_then(|name| self.rules.get(name)) {
            (self.held).push(json!({"play_stream":{"ticket":ticket,"events":events}}));
        }
        match held {
            true => Ok(()),
            false => self.release(browser),
        }
    }

    fn release(&mut self, browser: &mut dyn Browser) -> Result<(), Problem> {
        for stream in std::mem::take(&mut self.held) {
            (browser.ask(&stream)).map_err(|e| Problem::browser("stream", e))?;
        }
        Ok(())
    }

    /// Whether the test itself broke the stream of this resource.
    fn broke(&self, name: &str, message: &str) -> bool {
        self.broken.contains(name)
            && ["Stream interrupted", "WebSocket closed: 1006"].contains(&message)
    }
}

#[derive(serde::Deserialize)]
struct Clock {
    now: f64,
    /// The next deadline.
    next: Option<f64>,
    fired: usize,
    done: bool,
    /// Why the app refused the turn of a timer, or why the step ran too many.
    refused: Option<String>,
}

fn ask_clock(browser: &mut dyn Browser, request: Value) -> Result<Clock, Problem> {
    let found = browser.ask(&json!({ "clock": request }));
    found
        .and_then(|found| serde_json::from_value(found).map_err(|why| why.to_string()))
        .map_err(|why| Problem::browser("clock", why))
}

/// Whether the app still waits for a reply.
fn live(browser: &mut dyn Browser) -> Result<impl Fn(&Answered) -> bool, Problem> {
    let live = (browser.live()).map_err(|e| Problem::browser("requests", e))?;
    Ok(move |(work, _): &Answered| live.contains(&work.capability.ticket))
}

/// The reply that the app took, if it still waited for one.
fn give(
    browser: &mut dyn Browser,
    work: &Work<CapabilityInfo>,
    reply: Option<Reply>,
) -> Result<Option<Reply>, Problem> {
    let ticket = work.capability.ticket;
    let (method, url) = (&work.method, &work.url);
    if method == CALL {
        let step = match &reply {
            None => CallStep::Own,
            Some(Reply::Called(Ok(bytes))) => {
                let value = browser.plan().and_then(|plan| returned(plan, url, bytes));
                CallStep::Value(value.map_err(|e| Problem::browser(url, e))?)
            }
            Some(Reply::Called(Err(failure))) => CallStep::Failure(failure),
            Some(_) => unreachable!("a call takes the result of a call"),
        };
        call_step(browser, work, step)?;
        return Ok(reply);
    }
    let reply = reply.expect("a request takes a reply");
    let taken = browser.answer(ticket, &reply);
    let taken = taken.map_err(|e| Problem::browser(&format!("reply to {method} {url}"), e))?;
    Ok(taken.then_some(reply))
}

fn call_step(
    browser: &mut dyn Browser,
    work: &Work<CapabilityInfo>,
    step: CallStep,
) -> Result<(), Problem> {
    let done = browser.call(work.capability.ticket, step);
    done.map_err(|e| Problem::browser(&format!("call of {}", work.url), e))
}

/// The value that the source itself would return in JavaScript. The page takes only a whole account
/// record, whichever of its fields the app declares.
fn returned(plan: &Plan, source: &str, bytes: &[u8]) -> Result<Value, String> {
    let row = plan.sources.iter().find(|s| plan.str(s.name) == source);
    let shape = Shape::from_plan(plan, row.ok_or("no such source")?.ty)?;
    let value = exact_plan::Value::from_bytes(bytes).map_err(|e| e.to_string())?;
    let mut value = exact_js_value::to_json(&value, &shape)?;
    if let ("exactAccount", Some(account)) = (source, value.as_object_mut()) {
        let signed_in = match account.get("state") {
            Some(state) => state == "signed-in",
            None => account.get("subject").is_some_and(|subject| subject != ""),
        };
        let (state, subject) = match signed_in {
            true => ("signed-in", SUBJECT),
            false => ("signed-out", ""),
        };
        for (field, default) in [("state", state), ("subject", subject), ("error", "")] {
            account.entry(field).or_insert_with(|| default.into());
        }
    }
    Ok(value)
}

/// Which calls wait for the runner: each one, or those of the sources that the case answers or
/// defers.
fn held_calls(test: &TestDecl, plan: Option<&Plan>) -> Value {
    let holds = |s: &Step| {
        matches!(
            s,
            Step::BeforeData { .. } | Step::DeferSend { .. } | Step::Burst { .. }
        )
    };
    if test.steps.iter().any(holds) {
        return json!(true);
    }
    let names = test.steps.iter().filter_map(|step| match step {
        Step::AnswerCall { source, .. }
        | Step::FailCall { source, .. }
        | Step::DeferCall { source, .. } => Some(source.as_str()),
        _ => None,
    });
    let renamed = plan.map(renamed).unwrap_or_default();
    let names = names.map(|name| renamed.get(name).copied().unwrap_or(name));
    json!(names.collect::<Vec<_>>())
}

/// The module calls that go on for as long as a resource reads them.
fn module_streams(plan: &Plan) -> Value {
    let live = plan.modules.iter().filter(|m| m.live && !m.send);
    live.map(|m| json!(plan.str(plan.source(m.source).name)))
        .collect()
}

/// The paths of the page's own origin that the case answers. The page holds only these requests of
/// `app.ts`, because it also loads its own files.
fn local_answers(test: &TestDecl) -> Value {
    let paths = test.steps.iter().filter_map(|step| match step {
        Step::AnswerFetch { prefix, method, .. } => Some((prefix, method.as_ref())),
        Step::FailFetch { prefix, .. } => Some((prefix, None)),
        _ => None,
    });
    let paths = paths.filter(|(prefix, _)| prefix.starts_with('/'));
    paths
        .map(|(prefix, method)| json!({"prefix":prefix,"method":method}))
        .collect()
}

fn settings(browser: &dyn Browser, launch: &[Step]) -> Result<Value, (Span, Problem)> {
    let mut config = json!({});
    let mut media = Vec::new();
    let mut stored = Vec::new();
    let failed = |(span, why)| (span, Problem::Failed(why));
    if let Some((time, zone)) = launching::time(launch).map_err(failed)? {
        config["epoch"] = json!(time.epoch_at_zero);
        config["zone"] = json!(zone);
    }
    if let Some(locale) = launching::locale(launch).map_err(failed)? {
        config["locale"] = json!(locale);
    }
    for step in launch {
        match step {
            Step::Size { width, height, .. } => {
                config["size"] = json!({"width":width,"height":height})
            }
            Step::Prefer { name, value, span } => {
                if !matches!(
                    (name.as_str(), value.as_str()),
                    ("prefers-color-scheme", "dark" | "light")
                        | ("prefers-reduced-motion", "reduce" | "no-preference")
                        | ("pointer", "coarse" | "fine")
                        | ("permission.notifications", "granted" | "denied")
                ) {
                    return Err((
                        *span,
                        Problem::Failed(format!(
                            "unsupported test preference `prefer {name} {value}`"
                        )),
                    ));
                }
                match name.as_str() {
                    "pointer" => config["touch"] = json!(value == "coarse"),
                    "permission.notifications" => config["notifications"] = json!(value),
                    _ => media.push(json!({"name":name,"value":value})),
                }
            }
            Step::Stored { name, value, span } => {
                let item = browser.stored(name, value).map_err(|why| (*span, why))?;
                stored.push(item);
            }
            _ => {}
        }
    }
    config["stored"] = json!(stored);
    config["media"] = json!(media);
    Ok(config)
}

/// The errors of a refused web build go to `findings`, once for all tests.
pub(super) fn run(
    publish: &Publish,
    app: &Path,
    tests: &[Case<'_>],
    findings: &mut Vec<Diagnostic>,
) -> impl Iterator<Item = (TestResult, Vec<String>)> {
    let known_ids = LazyCell::new(|| authored_test_ids(app, Some("web")));
    let hint = |target: &str| missing_hint(target, &known_ids);
    let mut rows: Vec<_> = tests.iter().map(|_| Row::default()).collect();
    let mut published = None;
    let mut last = 0;
    for (index, (case, row)) in tests.iter().zip(&mut rows).enumerate() {
        let Case { root, source, test } = *case;
        let result = &mut row.result;
        let steps = match preflight(source, test, root) {
            Ok(steps) => steps,
            Err(error) => {
                result.unknown = Some(error);
                continue;
            }
        };
        let session = published.get_or_insert_with(|| {
            case.publish(app, "web", findings, |root, out| {
                publish(root, &out.join("web"))
            })
        });
        let (browser, _) = match session {
            Ok(session) => session,
            Err(why) => {
                result.unknown = Some((test.span, format!("Browser launch: {why}")));
                continue;
            }
        };
        let (launch, _) = Step::split_launch(&test.steps);
        let config = match settings(&**browser, launch) {
            Ok(mut settings) => {
                let calls = held_calls(test, browser.plan().ok());
                if calls != json!([]) {
                    settings["calls"] = calls;
                }
                let streams = browser.plan().map_or(json!([]), module_streams);
                if streams != json!([]) {
                    settings["streams"] = streams;
                }
                let local = local_answers(test);
                if local != json!([]) {
                    settings["local"] = local;
                }
                settings
            }
            Err((span, problem)) => {
                problem.record(span, result);
                continue;
            }
        };
        last = index;
        if let Err(Unset { setting, why }) = browser.configure(&config) {
            let line = launch
                .iter()
                .find(|step| setting.as_deref() == Some(step.kind()));
            let span = line.map_or(test.span, Step::span);
            result.unknown = Some((span, format!("Browser setup: {why}")));
            continue;
        }
        let mut remembered = Remembered {
            screenshots: BTreeMap::new(),
            layouts: Layouts::default(),
            hint: &hint,
        };
        let mut journal = TestJournal::new("web", &config);
        let mut requests = Requests::new(test, root);
        let mut finished = true;
        let failed = |(span, why)| (span, Problem::Failed(why));
        let prepared = browser
            .plan()
            .map_err(|why| (test.span, Problem::Incomplete(why)));
        if let Err((span, problem)) = prepared.and_then(|plan| {
            undeclared_call(&test.steps, plan, browser_calls(plan))
                .map_or(Ok(()), |found| Err(failed(found)))?;
            let mut table = requests.faults.lock();
            table.root = if app.is_file() { root } else { app }.into();
            table.secrets = Secrets::new(table.root.clone());
            (table.prepare_browser(plan)).map_err(|why| failed((test.span, why)))
        }) {
            problem.record(span, result);
            continue;
        }
        for (span, step) in steps {
            requests.faults.lock().active_step = span;
            let browser = &mut **browser;
            let input = matches!(
                step,
                Action::Input(..) | Action::Gesture(_) | Action::Burst(false)
            );
            let burst = std::mem::take(&mut requests.burst);
            requests.burst = burst && !matches!(step, Action::Burst(false));
            let turn = input || matches!(step, Action::Open(_) | Action::Reload(_));
            let independent = step.is_independent();
            let done = requests
                .serve(browser, &mut journal, false)
                .and_then(|()| {
                    if turn && !burst || matches!(step, Action::Burst(true)) {
                        requests.batch.clear();
                    }
                    step.execute(
                        browser,
                        &mut journal,
                        &mut requests,
                        &mut row.inputs,
                        &mut remembered,
                    )
                })
                .and_then(|()| match turn {
                    true => requests.serve(browser, &mut journal, true),
                    false => Ok(()),
                })
                .and_then(|()| match input {
                    true => requests.release(browser, &mut journal),
                    false => Ok(()),
                });
            result.failures.append(&mut requests.missed);
            if let Err(problem) = done {
                let mismatch = matches!(problem, Problem::Failed(_));
                problem.record(span, result);
                if !(independent && mismatch) {
                    finished = false;
                    break;
                }
            }
        }
        // Only `expect no failures` needs a page whose failures can be read.
        let _ = checks::observe(&mut **browser, &mut requests);
        requests.report(finished, result);
        if result.unknown.is_none() {
            result.checkpoint = Some(journal.checkpoint());
        }
    }
    if let Some(Ok((mut browser, dir))) = published {
        let mut errors = Vec::new();
        match browser.send(Record::Close).result {
            Ok(Hosted::Closed) => {}
            Err(e) => errors.push(format!("Browser cleanup: {}", e.message)),
            _ => errors.push("Missing browser close receipt".into()),
        }
        drop(browser);
        if let Err(e) = dir.close() {
            errors.push(format!("Remove test directory: {e}"));
        }
        if !errors.is_empty() {
            let i = last;
            let result = &mut rows[i].result;
            let (_, why) = result
                .unknown
                .get_or_insert((tests[i].test.span, String::new()));
            if !why.is_empty() {
                why.push_str(". ");
            }
            why.push_str(&errors.join(". "));
            if result.failures.is_empty() {
                result.checkpoint = None;
            }
        }
    }
    rows.into_iter().map(|r| (r.result, r.inputs))
}

/// What one test keeps for later checks, by name.
struct Remembered<'a> {
    screenshots: BTreeMap<&'a str, Vec<u8>>,
    layouts: Layouts<Problem>,
    /// What may be meant by a test ID that no node has.
    hint: &'a dyn Fn(&str) -> String,
}

#[derive(Clone)]
pub enum Problem {
    Failed(String),
    /// The browser cannot answer, so the case is `unknown`.
    Incomplete(String),
}

/// A reading that the runner cannot use.
impl From<String> for Problem {
    fn from(why: String) -> Self {
        Self::Incomplete(why)
    }
}

impl Problem {
    fn browser(stage: &str, why: String) -> Self {
        Self::Incomplete(format!("Browser {stage}: {why}"))
    }

    pub(super) fn record(self, span: Span, result: &mut TestResult) {
        match self {
            Self::Failed(why) => result.failures.push((span, why)),
            Self::Incomplete(why) => result.unknown = Some((span, why)),
        }
    }
}

impl<'a> Action<'a> {
    /// Whether later steps can run after this one finds a mismatch.
    fn is_independent(&self) -> bool {
        match self {
            Self::Check(step) => !matches!(step, Step::RememberLayout { .. }),
            Self::Screenshot(.., within) => within.is_some(),
            _ => matches!(self, Self::Requests(_) | Self::Text(..) | Self::Tree(..)),
        }
    }

    fn execute(
        self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        requests: &mut Requests,
        inputs: &mut Vec<String>,
        remembered: &mut Remembered<'a>,
    ) -> Result<(), Problem> {
        use Problem::{Failed, Incomplete};
        let mut absent = false;
        let mut send = |record, stage: &str| {
            let unavailable = |why| Problem::browser(stage, why);
            let answer = journal.send(browser, record);
            let result = answer.result.map_err(|e| {
                absent = e.id == ids::SESSION_NO_TARGET.name;
                if e.id == ids::SESSION_NO_TARGET.name || e.id == ids::SESSION_REFUSED.name {
                    Failed(e.message)
                } else {
                    unavailable(e.message)
                }
            })?;
            if answer.at.applied != answer.at.presented {
                return Err(unavailable("the current revision was not presented".into()));
            }
            Ok(result)
        };
        match self {
            Self::Reply(Step::AnswerEvents {
                resource, events, ..
            }) => requests.streams.arm(browser, resource, events)?,
            Self::Reply(step) => {
                requests.faults.lock().arm(step);
            }
            Self::Defer(step) => requests.defer(browser, journal, step)?,
            Self::Requests(step) => requests.check(step)?,
            Self::Open(url) => match send(Record::Open(url.into()), "open")? {
                Hosted::Opened(Ok(_)) => inputs.push(format!("open {url}")),
                Hosted::Opened(Err(e)) => {
                    return Err(Failed(format!("open {url}: {}. {}", e.detail, e.fix)))
                }
                _ => return Err(Incomplete(format!("the browser did not open {url}"))),
            },
            Self::Clock(arg) => {
                inputs.push(format!("clock {arg}"));
                let by = clock(arg).expect("preflight admits only these moves");
                requests.clock(browser, journal, by)?;
            }
            Self::Check(step) => checks::check(browser, requests, &mut remembered.layouts, step)?,
            Self::Resize(width, height) => {
                browser
                    .ask(&json!({"resize":{"width":width,"height":height}}))
                    .map_err(|why| Problem::browser("resize", why))?;
                journal.resized(width, height);
                inputs.push(format!("resize {width}x{height}"));
                requests.serve(browser, journal, true)?;
            }
            Self::Reload(url) => {
                let observed = checks::observe(browser, requests);
                if requests.faults.lock().watch_failures {
                    observed?;
                }
                browser
                    .ask(&json!({"reload":true}))
                    .map_err(|why| Problem::browser("reload", why))?;
                requests.reload();
                inputs.push("reload".into());
                Self::Open(url).execute(browser, journal, requests, inputs, remembered)?;
            }
            Self::Input(record, name) => match send(record, &name)? {
                Hosted::Input {
                    verdict: Verdict::Accepted,
                    through: Through::Platform,
                } => inputs.push(name),
                Hosted::Input {
                    through: Through::Engine(why),
                    ..
                } => return Err(Failed(format!("{name}: {why}"))),
                Hosted::Input { .. } => {
                    return Err(Failed(format!("the browser did not accept {name}")))
                }
                _ => return Err(Incomplete(format!("missing browser receipt for {name}"))),
            },
            Self::Gesture(gesture) => {
                gesture.execute(browser, journal, requests, inputs, remembered)?
            }
            Self::Burst(open) => requests.burst = open,
            Self::Tree(id, expected) => {
                let Hosted::Has(present) = send(Record::Has(id.into()), "expect tree")? else {
                    return Err(Incomplete(format!(
                        "could not find {id:?} in the browser tree"
                    )));
                };
                if let Some(why) = expect::tree(id, expected, present) {
                    return Err(Failed(why));
                }
            }
            Self::Screenshot(id, rect, name, within) => {
                let capture = Record::Screenshot {
                    test_id: id.into(),
                    rect,
                };
                let Hosted::Screenshot(png) = send(capture, "screenshot")? else {
                    return Err(Incomplete(format!("no screenshot for {id:?}")));
                };
                let [_, _, width, height] = rect;
                let pixels = rgba(&png, width, height)
                    .map_err(|why| Incomplete(format!("screenshot {id:?}: {why}")))?;
                if let Some(tolerance) = within {
                    let saved = remembered
                        .screenshots
                        .get(name)
                        .ok_or_else(|| Incomplete(format!("no screenshot named {name:?}")))?;
                    if let Some(why) = expect::screenshot(
                        (id, name, tolerance),
                        (saved, &pixels),
                        (width as usize, 4),
                        (width, height),
                    ) {
                        return Err(Failed(why));
                    }
                } else {
                    remembered.screenshots.insert(name, pixels);
                }
            }
            Self::Text(id, expected) => {
                let actual = match send(Record::Texts(id.into()), "expect text") {
                    Ok(Hosted::Texts(parts)) => Some(parts.concat()),
                    Ok(_) => return Err(Incomplete(format!("could not read text for {id:?}"))),
                    Err(Failed(_)) if absent => None,
                    Err(problem) => return Err(problem),
                };
                let hint = || (remembered.hint)(id);
                if let Some(why) = expect::text(id, expected, actual.as_deref(), hint) {
                    return Err(Failed(why));
                }
            }
        }
        Ok(())
    }
}

fn rgba(encoded: &str, width: u32, height: u32) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut decoder = png::Decoder::new(std::io::Cursor::new(STANDARD.decode(encoded)?));
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    if reader.info().size() != (width, height)
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
    {
        return Err(format!("expected a {width} by {height} color crop").into());
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("oversized crop")?];
    reader.next_frame(&mut pixels)?;
    reader.finish()?;
    Ok(pixels)
}

impl Case<'_> {
    /// The first admitted case publishes the app for every file that tests it.
    pub(super) fn publish<T>(
        &self,
        app: &Path,
        platform: &str,
        findings: &mut Vec<Diagnostic>,
        launch: impl FnOnce(&Path, &Path) -> Result<T, Unpublished>,
    ) -> Result<(T, tempfile::TempDir), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let component = dir.path().join("component");
        let root = if app.is_file() {
            standalone(app, self.source, &component, platform)?;
            &component
        } else {
            app
        };
        match launch(root, dir.path()) {
            Ok(host) => Ok((host, dir)),
            Err(Unpublished::Failed(why)) => Err(why),
            Err(Unpublished::Refused(mut found)) => {
                for range in found.iter_mut().filter_map(|f| f.range.as_mut()) {
                    name_source(range, root, app, self.source);
                }
                findings.append(&mut found);
                let name = match platform {
                    "ios" => "iOS",
                    "windows" => "Windows",
                    other => other,
                };
                let suffix = if platform == "web" {
                    ", so no page opened"
                } else {
                    ""
                };
                Err(format!("the {name} build refused the app{suffix}"))
            }
        }
    }
}

/// The folder that holds what a component file may import.
fn component_root(parent: &Path) -> &Path {
    let mut folders = parent.ancestors();
    (folders.find(|p| p.join("app.contract").is_file())).unwrap_or(parent)
}

/// Turn a place in the published copy `root` into one in the files of the app or component `app`.
fn name_source(range: &mut exact_diag::Range, root: &Path, app: &Path, source: &str) {
    let copied = Path::new(&range.file);
    let copied = copied.strip_prefix(root).unwrap_or(copied);
    // The build names some files from the parent of the app's folder.
    let own = root
        .file_name()
        .and_then(|folder| copied.strip_prefix(folder).ok());
    let own = own.filter(|own| root.join(own).is_file()).unwrap_or(copied);
    let named = if !app.is_file() {
        app.join(own)
    } else if own == Path::new("app.contract") {
        // `standalone` writes other import paths, which moves the bytes after them.
        let text = std::fs::read_to_string(root.join(own)).unwrap_or_default();
        for at in [&mut range.start, &mut range.end] {
            *at = (*at + source.len()).saturating_sub(text.len());
        }
        app.to_owned()
    } else {
        component_root(app.parent().unwrap_or(app)).join(own)
    };
    range.file = named.display().to_string();
}

// A development publication reads app.contract. Keep the selected component
// first and resolve its relative imports from the original directory.
fn standalone(entry: &Path, source: &str, dir: &Path, platform: &str) -> Result<(), String> {
    use contract_syntax::{Lexer, TokenKind};
    use std::fs;
    let io = |e: std::io::Error| e.to_string();
    let parent = entry.parent().unwrap().canonicalize().map_err(io)?;
    let root = component_root(&parent);
    let mut text = source.to_owned();
    if root != parent {
        let tokens = Lexer::tokenize(source, 1).map_err(|e| e.message)?;
        for pair in tokens.windows(2).rev() {
            let (TokenKind::Ident(word), TokenKind::Str(path)) = (&pair[0].kind, &pair[1].kind)
            else {
                continue;
            };
            if word != "from"
                || !path.ends_with(".contract")
                || !(path.starts_with("./") || path.starts_with("../"))
            {
                continue;
            }
            let resolved = parent.join(path).canonicalize().map_err(io)?;
            let local = resolved
                .strip_prefix(root)
                .map_err(|_| format!("{path} leaves the app directory"))?;
            let (start, end) = contract::edits::span_byte_range(source, pair[1].span).unwrap();
            text.replace_range(
                start..end,
                &json!(format!("./{}", local.display())).to_string(),
            );
        }
    }
    // A build checks each platform file against the file it replaces, which the graph names as
    // consulted, beside every file it looked for and did not find.
    let entry = root.join("app.contract");
    let mut session = contract::CompileSession::for_target(Some(platform));
    session.set_contract_overlay(&entry, text.as_str());
    let graph = session.source_graph(&entry);
    if let Some(error) = graph.errors.first() {
        return Err(error.to_string());
    }
    let sources = graph.sources.iter().map(|source| &source.path);
    for path in sources.chain(&graph.consulted) {
        let contract = path.extension().is_some_and(|e| e == "contract") && path.is_file();
        if let (Ok(relative), true) = (path.strip_prefix(root), contract) {
            let to = dir.join(relative);
            fs::create_dir_all(to.parent().unwrap()).map_err(io)?;
            fs::copy(path, to).map_err(io)?;
        }
    }
    fs::create_dir_all(dir).map_err(io)?;
    fs::write(dir.join("app.contract"), text).map_err(io)?;
    fs::write(
        dir.join("app.json"),
        r#"{"name":"Test","app":{"id":"test.component","name":"Test"}}"#,
    )
    .map_err(io)
}
