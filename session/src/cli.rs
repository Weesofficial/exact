//! The operations of `exact` that reach a session, one handler per row of the operation
//! table. Each runs in its own process: it attaches to the session of the app in the
//! current directory, makes its requests, and reports the checkpoint it left.
// A refusal is the one record a command returns, built once per process.
#![allow(clippy::result_large_err)]

use crate::api::{self, Answer, Code, Op, Range, Refused, Until};
use crate::client::Client;
use exact_diag::{ids, Applicability, Diagnostic, Fix, Id};
use exact_engine_api::{Answered, CapabilityInfo, Event, Question, Reply, Ticket, Verdict, Work};
use exact_op::{Outcome, Request};
use exact_session_host::{Answered as Hosted, Record, StyleChange, Through};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[path = "lookup.rs"]
mod lookup;
pub use lookup::{lookup, provenance};
mod answers;
mod frames;
mod ios_test;
mod windows_test;
pub use windows_test::{windows_test, Shot, Start as WindowsStart, WindowsTestHost};
mod selection;
mod test_files;
mod unsaved;
pub mod web_test;
pub use answers::{answer, requests, wait};
pub use selection::{deselect, select};
use test_files::run_tests;
pub(crate) use unsaved::not_saved;

type Done = Result<Outcome, Diagnostic>;

/// Attach to the app's session and act; any refusal is the outcome's one finding.
fn run(request: &Request, act: impl FnOnce(&Request, &Client) -> Done) -> Outcome {
    let attached = app(request).and_then(|app| attach(&app));
    acted(request, attached, |client| act(request, client))
}

/// A refusal once a session answered carries the checkpoint it stands at.
fn acted(
    request: &Request,
    client: Result<Client, Diagnostic>,
    act: impl FnOnce(&Client) -> Done,
) -> Outcome {
    let mut client = match client {
        Ok(client) => client,
        Err(refused) => return Outcome::refused(vec![refused]),
    };
    client.verb = Some(request.verb);
    act(&client).unwrap_or_else(|refused| Outcome {
        result: json!({ "checkpoint": client.checkpoint() }),
        ..Outcome::refused(vec![refused])
    })
}

fn record(id: Id, message: impl Into<String>, fix: Fix) -> Diagnostic {
    Diagnostic::new(id, message).lost("Nothing ran.").fix(fix)
}

fn explained(id: Id, message: impl Into<String>) -> Diagnostic {
    let title = format!("Read the rule for {}", id.name);
    let fix = Fix::command(title, Applicability::None, ["exact", "explain", id.name]);
    record(id, message, fix)
}

fn app(request: &Request) -> Result<PathBuf, Diagnostic> {
    let found = request.cwd.join("app.contract").is_file();
    let message = "no app.contract in the current directory";
    let missing = || explained(ids::SESSION_NO_APP, message).expected("an app directory");
    found.then(|| request.cwd.clone()).ok_or_else(missing)
}

/// The request as made from the app folder its target names.
pub fn in_folder(request: &Request) -> Result<Request, Diagnostic> {
    let mut request = request.clone();
    if let Some(folder) = request.target.take() {
        request.cwd.push(&folder);
        app(&request).map_err(|mut missing| {
            missing.message = format!("no app.contract in `{folder}`");
            missing
        })?;
    }
    Ok(request)
}

/// Runs an authored Contract test in its own hostless session.
pub fn authored_test(request: &Request) -> Outcome {
    run_tests(request, None, None)
}

pub type RustAnswers = std::collections::BTreeMap<(String, Vec<u8>), Vec<u8>>;

pub struct TypeScriptInput<'a> {
    pub app: &'a Path,
    pub declarations: &'a str,
    pub sources: &'a [String],
    pub settings: std::collections::BTreeMap<String, Option<String>>,
    pub api_bases: &'a std::collections::BTreeMap<String, String>,
    /// Given where the session has a store for `exact:secrets`. Elsewhere the build refuses
    /// the import.
    pub secrets: Option<ReservedSecrets>,
    /// The sources that share the session actor.
    pub actor: &'a [String],
    /// Whether `app.ts` imports direct functions or tables from `app.rs`.
    pub direct: bool,
}

/// The names `exact:secrets` cannot use.
pub struct ReservedSecrets {
    /// The `auth.secret` in `app.json`.
    pub auth: Option<String>,
    /// Every name a `{secret:name}` header uses.
    pub headers: std::collections::BTreeSet<String>,
}

/// The CLI owns the compilers. Device session libraries never link them.
#[derive(Clone, Copy, Debug)]
pub struct AppBuilder {
    pub typescript: fn(TypeScriptInput<'_>) -> Result<Vec<u8>, String>,
    pub rust: fn(&Path, &exact_plan::Plan) -> Result<Option<RustAnswers>, String>,
    /// Whether the browser can build the app sources for `exact test web`.
    pub web: fn(&Path, &exact_plan::Plan, &contract::SourceMap) -> bool,
}

pub fn test_with_builder(request: &Request, build: AppBuilder) -> Outcome {
    run_tests(request, Some(build), None)
}

fn offline_images() -> bool {
    std::env::var_os("EXACT_TEST_OFFLINE_IMAGES").is_some_and(|v| v == "1")
}

pub fn web_test(request: &Request, publish: &web_test::Publish) -> Outcome {
    run_tests(request, None, Some(Driver::Web(publish)))
}

/// Reinstall the publication between cases, including after a live gesture.
pub trait IosTestHost: exact_session_host::Host {
    fn reset_case(&mut self) -> Result<(), String>;
}

type LaunchIos<'a> =
    dyn Fn(&Path, &Path) -> Result<Box<dyn IosTestHost>, web_test::Unpublished> + 'a;

#[derive(Clone, Copy)]
enum Driver<'a> {
    Windows(windows_test::Publish),
    Web(&'a web_test::Publish<'a>),
    Ios(&'a LaunchIos<'a>),
}

pub fn ios_test(request: &Request, launch: &LaunchIos) -> Outcome {
    run_tests(request, None, Some(Driver::Ios(launch)))
}

fn platform_input(step: &contract_syntax::Step) -> Option<(Record, String)> {
    use contract_syntax::{Step, TapForm};
    Some(match step {
        Step::Tap {
            target,
            form: TapForm::Press,
            modifiers,
            ..
        } if modifiers.is_empty() => (Record::Press(target.clone()), format!("press {target}")),
        Step::Type {
            target,
            text,
            append: false,
            ..
        } => {
            let edit = Record::Type {
                test_id: target.clone(),
                text: text.clone(),
            };
            // The field may be secure.
            (edit, format!("type {target}"))
        }
        Step::Back { .. } => (Record::Back, "back".into()),
        _ => return None,
    })
}

fn attach(app: &Path) -> Result<Client, Diagnostic> {
    let dir = crate::default_dir(app).map_err(|e| internal(&e.to_string()))?;
    Client::connect(&dir).map_err(|_| not_running())
}

fn not_running() -> Diagnostic {
    let (title, argv) = ("Open the app's first URL", ["exact", "open", "/"]);
    let fix = Fix::command(title, Applicability::PossiblyWrong, argv);
    record(
        ids::SESSION_NOT_RUNNING,
        "no session runs for this app",
        fix,
    )
}

pub(super) fn internal(message: &str) -> Diagnostic {
    let argv = ["exact", "version", "--json"];
    let fix = Fix::command("Report this defect", Applicability::None, argv);
    let message = format!("the session failed: {message}");
    record(ids::CLI_INTERNAL, message, fix)
}

fn refused(r: Refused) -> Diagnostic {
    let id = match r.code {
        Code::Closed => return not_running(),
        Code::Missed => ids::SESSION_WAIT_MISSED,
        Code::UnknownCheckpoint => ids::SESSION_UNKNOWN_CHECKPOINT,
        Code::NotReproduced => ids::SESSION_NOT_REPRODUCED,
        Code::Busy | Code::Engine | Code::EditRefused => ids::SESSION_REFUSED,
        Code::NoHost => ids::CLI_HOST_UNSUPPORTED,
        Code::OutOfOrder | Code::Malformed => return internal(&r.message),
    };
    explained(id, r.message)
}

fn engine_refused(what: &str, verdict: Verdict) -> Diagnostic {
    let message = format!("{what}: the engine answered {verdict:?}");
    let d = explained(ids::SESSION_REFUSED, message);
    d.expected("Accepted").actual(verdict.fix())
}

fn reply_owner_refused(ticket: u64, host: Option<&str>) -> Diagnostic {
    let command = ["exact", "requests"].into_iter().chain(host);
    record(
        ids::SESSION_REFUSED,
        format!("answering {ticket}: the request's owner lease has changed"),
        Fix::command(
            "Discard the old reply. List the current request and answer its release.",
            Applicability::MachineApplicable,
            command,
        ),
    )
}

type Pick<T> = fn(Answer) -> Result<T, Answer>;

/// One request, and the one kind of answer it should give.
fn ask<T>(client: &Client, op: Op, pick: Pick<T>) -> Result<T, Diagnostic> {
    asked(client, None, op, pick)
}

/// [`ask`], for a request aimed at `host`: a refusal to hold it names it.
fn asked<T>(client: &Client, host: Option<&str>, op: Op, pick: Pick<T>) -> Result<T, Diagnostic> {
    let named = |d: Diagnostic| match host.filter(|_| d.id == ids::CLI_HOST_UNSUPPORTED.name) {
        Some(host) => d.host_fact(host, "the session holds no host by this name"),
        None => d,
    };
    let answer = client.call(op).map_err(|mut r| {
        if let (Code::Engine, Some(verb)) = (r.code, client.verb) {
            r.message = format!("exact {verb}: {}", r.message);
        }
        named(refused(r))
    })?;
    pick(answer).map_err(unexpected)
}

fn unexpected(answer: Answer) -> Diagnostic {
    internal(&format!("an answer of another kind: {answer:?}"))
}

/// One record to the host the session holds by `host`; a refusal is the host's.
fn on(client: &Client, host: &str, record: Record) -> Result<Hosted, Diagnostic> {
    on_host(client, host, host_op(host, record)?)
}

fn on_host(client: &Client, host: &str, op: Op) -> Result<Hosted, Diagnostic> {
    let value = asked(client, Some(host), op, |answer| match answer {
        Answer::Host(value) | Answer::Edited { host: value, .. } => Ok(value),
        other => Err(other),
    })?;
    host_answer(value)
}

fn host_op(host: &str, record: Record) -> Result<Op, Diagnostic> {
    Ok(Op::Host {
        host: host.into(),
        record: serde_json::to_value(record).map_err(|e| internal(&e.to_string()))?,
    })
}

fn host_answer(value: Value) -> Result<Hosted, Diagnostic> {
    let answer: exact_session_host::Answer =
        serde_json::from_value(value).map_err(|e| internal(&e.to_string()))?;
    answer.result.map_err(|d| *d)
}

fn other(answered: Hosted) -> Diagnostic {
    internal(&format!("the host answered another kind: {answered:?}"))
}

/// The requests outstanding on the request's host, or the engine.
fn listed(r: &Request, client: &Client) -> Result<Vec<Work<CapabilityInfo>>, Diagnostic> {
    match r.host {
        Some(host) => host_requests(client, host, false, (r.verb == "answer").then_some(r.verb)),
        None => outstanding(client),
    }
}

fn host_requests(
    client: &Client,
    host: &str,
    live: bool,
    before: Option<&str>,
) -> Result<Vec<Work<CapabilityInfo>>, Diagnostic> {
    let op = match before {
        _ if live => host_op(host, Record::LiveRequests)?,
        Some(verb) if crate::is_ios(host) || host == "macos" => Op::RequestsBefore {
            host: host.into(),
            verb: verb.into(),
        },
        _ => host_op(host, Record::Requests)?,
    };
    match on_host(client, host, op)? {
        Hosted::Requests(work) => Ok(work),
        answered => Err(other(answered)),
    }
}

/// An open, input or reply on a host, and what the host released and cancelled since.
fn step(client: &Client, host: &str, record: Record) -> Done {
    // An ordinary requests read can launch a replayable host before a drag is refused.
    let live = record.needs_live_host();
    let before = match host_requests(client, host, live, record.verb()) {
        // Back can return from a page without the app. That page lists no requests.
        Err(refusal) if record == Record::Back && refusal.id == ids::SESSION_REFUSED.name => vec![],
        requests => requests?,
    };
    let before: Vec<u64> = before.iter().map(|w| w.capability.ticket).collect();
    let reply_ticket = match &record {
        Record::Reply { capability, .. } => Some(capability.ticket),
        _ => None,
    };
    let answer = on(client, host, record)?;
    match answer {
        Hosted::Input { verdict, .. } if verdict != Verdict::Accepted => {
            return Err(engine_refused("the input", verdict))
        }
        Hosted::Replied(Verdict::OwnerGone) if reply_ticket.is_some() => {
            return Err(reply_owner_refused(reply_ticket.unwrap(), Some(host)));
        }
        Hosted::Replied(v) if !v.delivered() => return Err(engine_refused("the answer", v)),
        _ => {}
    }
    let after = host_requests(client, host, live, None)?;
    let released = released_since(&before, &after);
    let (Hosted::Cancelled(cancelled), Hosted::Url(url)) = (
        on(client, host, Record::Cancelled)?,
        on(client, host, Record::Url)?,
    ) else {
        return Err(internal("the host answered another kind"));
    };
    let mut done = settled(client, url, released, cancelled);
    let through = match answer {
        Hosted::Scrolled { position, through } => {
            done.result["position"] = json!(position);
            Some(through)
        }
        Hosted::Input { through, .. } => Some(through),
        Hosted::Clocked { now_ms } => {
            done.result["now_ms"] = json!(now_ms);
            None
        }
        Hosted::Replied(v @ (Verdict::CommitRefused | Verdict::ReplyRefused)) => {
            report_reply_refusal(&mut done, v, None);
            None
        }
        Hosted::ReplyCommitRefused { cause } => {
            report_reply_refusal(&mut done, Verdict::CommitRefused, Some(&cause));
            None
        }
        Hosted::ReplyRefused { cause } => {
            report_reply_refusal(&mut done, Verdict::ReplyRefused, Some(&cause));
            None
        }
        _ => None,
    };
    if let Some(through) = through {
        done.result["through"] = json!(match through {
            Through::Platform => "platform".to_string(),
            Through::Engine(why) => format!("engine: {why}"),
        });
    }
    Ok(done)
}

fn sync(client: &Client, question: Question) -> Result<Answered, Diagnostic> {
    let either: Pick<Result<Answered, Verdict>> = |a| match a {
        Answer::Answered(answered) => Ok(Ok(answered)),
        Answer::Verdict(v) => Ok(Err(v)),
        other => Err(other),
    };
    let answered = ask(client, Op::Sync(question), either)?;
    answered.map_err(|v| engine_refused("the question", v))
}

/// The first node carrying the test id.
fn find(client: &Client, test_id: &str) -> Result<u32, Diagnostic> {
    let (test_id, message) = (
        test_id.to_string(),
        format!("no node has test id `{test_id}`"),
    );
    match sync(client, Question::Find { test_id })? {
        Answered::Node(Some(node)) => Ok(node),
        _ => Err(explained(ids::SESSION_NO_TARGET, message)),
    }
}

fn progress(client: &Client) -> Result<api::Progress, Diagnostic> {
    ask(client, Op::Progress, pick!(Answer::Progress, p => p))
}

fn released_since(before: &[Ticket], after: &[Work<CapabilityInfo>]) -> Vec<Value> {
    after
        .iter()
        .filter(|work| !before.contains(&work.capability.ticket))
        .map(released)
        .collect()
}

fn released(w: &Work<CapabilityInfo>) -> Value {
    let (ticket, body) = (w.capability.ticket, String::from_utf8_lossy(&w.body));
    let (target, method, url, forced) = (&w.target, &w.method, &w.url, w.forced);
    json!({ "ticket": ticket, "target": target, "method": method, "url": url, "forced": forced, "body": body })
}

fn outstanding(client: &Client) -> Result<Vec<Work<CapabilityInfo>>, Diagnostic> {
    ask(client, Op::Outstanding, pick!(Answer::Work, w => w))
}

fn settle(
    client: &Client,
    from: u64,
    reply: Option<Ticket>,
) -> Result<(Outcome, api::Progress), Diagnostic> {
    let op = Op::Effects { from, reply };
    let effects =
        ask(client, op, pick!(Answer::Effects, e => e))?.map_err(|(index, verdict, commit)| {
            engine_refused(&format!("turn {index} ({commit})"), verdict)
        })?;
    let work = effects.released.iter().map(released).collect();
    let outcome = settled(client, effects.url, work, effects.cancelled);
    Ok((outcome, effects.progress))
}

fn report_reply_refusal(outcome: &mut Outcome, verdict: Verdict, cause: Option<&str>) {
    outcome.result["commit"] = json!({ "verdict": verdict });
    outcome.text.push_str(if verdict == Verdict::ReplyRefused {
        "Reply refused"
    } else {
        "Commit refused"
    });
    if let Some(cause) = cause {
        outcome.result["commit"]["cause"] = json!(cause);
        outcome.text.push_str(&format!(". {cause}"));
    }
    outcome.text.push('\n');
}

fn settled(client: &Client, url: String, released: Vec<Value>, cancelled: Vec<u64>) -> Outcome {
    settled_at(client.checkpoint(), url, released, cancelled)
}

fn settled_at(
    checkpoint: String,
    url: String,
    released: Vec<Value>,
    cancelled: Vec<u64>,
) -> Outcome {
    let count = released.len();
    let text = format!("{url} at {checkpoint}: {count} released, cancelled {cancelled:?}\n");
    let result = json!({ "checkpoint": checkpoint, "url": url, "released": released, "cancelled": cancelled });
    Outcome::new(result, text)
}

fn unrouted(r: crate::api::Unrouted) -> Diagnostic {
    let message = format!("the engine refused the URL: {:?}: {}", r.reason, r.detail);
    explained(ids::SESSION_REFUSED, message).actual(r.fix)
}

/// Post one input and run it as one turn, in one request, so no other runs it.
fn input(client: &Client, event: Event) -> Done {
    let from = progress(client)?.next_turn;
    let clock = matches!(event, Event::Clock { .. });
    let scroll = matches!(event, Event::Scroll { .. });
    let verdict = ask(client, Op::Input(event), pick!(Answer::Verdict, v => v))?;
    let (mut done, after) = settle(client, from, None)?;
    if after.next_turn == from {
        return Err(engine_refused("the input", verdict));
    }
    if clock {
        done.result["now_ms"] = json!(after.now_ms);
    }
    if let (true, Some(position)) = (scroll, after.position) {
        done.result["position"] = json!(position);
        done.text.push_str(&format!(
            "offset {} of {}px\n",
            position.offset, position.maximum
        ));
    }
    Ok(done)
}

fn target(request: &Request) -> &str {
    request.target.as_deref().unwrap_or_default()
}

pub fn open(request: &Request) -> Outcome {
    let live = request.flag("live");
    if live && !request.host.is_some_and(crate::is_ios) {
        return conflicting(
            "Use `exact open ios / --live` or omit --live for a replayable session.",
        );
    }
    if request.flag("handle") && request.host.is_none() {
        return conflicting("--handle needs a named host, such as web or ios");
    }
    let platform = match target_platform(request) {
        Ok(platform) => platform,
        Err(refusal) => return Outcome::refused(vec![refusal]),
    };
    let how = match platform {
        Some(platform) => vec!["--target", platform],
        None => Vec::from_iter(crate::startup::own_engine(request.host)),
    };
    let connected = app(request).and_then(|app| start(&app, &how));
    acted(request, connected, |client| {
        let url = target(request).to_string();
        if let Some(host) = request.host {
            let host = host.to_owned();
            let op = if live {
                Op::StartLiveOpen { host, url }
            } else {
                Op::StartOpen { host, url }
            };
            let info = asked(client, request.host, op, pick!(Answer::Handle, h => h))?;
            if request.flag("handle") {
                return Ok(handle_outcome(info, client.checkpoint()));
            }
            return wait_handle(client, info.handle, crate::api::LONGEST_WAIT_MS);
        }
        // A session from before `--target` cannot read `RunAs`.
        let progress = match platform {
            Some(name) => ask(
                client,
                Op::RunAs(name.into()),
                pick!(Answer::Progress, p => p),
            )?,
            None => progress(client)?,
        };
        if progress.platform.as_deref() != platform {
            return Err(runs_as_another(
                &url,
                progress.platform.as_deref(),
                platform,
            ));
        }
        let from = progress.next_turn;
        match ask(client, Op::Open(url), pick!(Answer::Opened, o => o))? {
            Ok(_) => settle(client, from, None).map(|(outcome, _)| outcome),
            Err(r) => Err(unrouted(r)),
        }
    })
}

/// The platform that `--target` names for a session or walk without a host.
fn target_platform(request: &Request) -> Result<Option<&'static str>, Diagnostic> {
    let Some(name) = request.string("target") else {
        return Ok(None);
    };
    if let Some(host) = request.host {
        let message = format!("`exact open {host}` runs the app on {host} itself. Leave out `--target`, or leave out `{host}` to run the app without a host.");
        return Err(test_files::malformed_target(request, message));
    }
    test_files::named_platform(request, name).map(Some)
}

/// A session keeps the platform its engine started as: its journal and edits belong to it.
fn runs_as_another(url: &str, runs: Option<&str>, asked: Option<&str>) -> Diagnostic {
    let runs = match runs {
        Some(platform) => format!("This session runs the app as {platform}. To keep using it, run `exact open {url} --target {platform}`"),
        None => format!("This session runs the app without a target. To keep using it, run `exact open {url}`"),
    };
    let asked = match asked {
        Some(platform) => format!("as {platform}"),
        None => "without a target".into(),
    };
    let fix = Fix::command(
        "End the session, then open the app again",
        Applicability::PossiblyWrong,
        ["exact", "close"],
    );
    let message = format!("{runs}. To run the app {asked}, close the session first.");
    record(ids::SESSION_REFUSED, message, fix)
}

#[cfg(not(unix))]
fn start(_: &Path, _: &[&str]) -> Result<Client, Diagnostic> {
    Err(explained(
        ids::CLI_HOST_UNSUPPORTED,
        "A resident session needs macOS or Linux.",
    ))
}

/// Attach to the app's session, or start this executable in session mode, `how` its last
/// arguments.
/// It prints one line once it answers.
#[cfg(unix)]
fn start(app: &Path, how: &[&str]) -> Result<Client, Diagnostic> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let dir = crate::default_dir(app).map_err(|e| internal(&e.to_string()))?;
    if let Ok(client) = Client::connect(&dir) {
        return Ok(client);
    }
    let exe = std::env::current_exe().map_err(|e| internal(&e.to_string()))?;
    let mut command = Command::new(&exe);
    command.arg("--session").args([app, &dir]);
    command.args(how);
    // Ctrl-C in the foreground client must leave the session and its handles alive.
    command.process_group(0).stdin(Stdio::null());
    command.stderr(Stdio::null());
    let child = command.stdout(Stdio::piped()).spawn();
    let mut child = child.map_err(|e| internal(&format!("{}: {e}", exe.display())))?;
    if let Err(why) = started(child.stdout.take().expect("piped")) {
        let _ = child.wait();
        let message = format!("the session did not start: {why}");
        if why.ends_with("`exact open web /`.") {
            let open = ["exact", "open", "web", "/"];
            let fix = Fix::command("Open it in a browser", Applicability::PossiblyWrong, open);
            return Err(record(ids::SESSION_NO_APP, message, fix));
        }
        return Err(explained(ids::SESSION_NO_APP, message));
    }
    Client::connect(&dir).map_err(|_| not_running())
}

/// The app's session, started if none runs. It opens no host.
pub fn resident(app: &Path) -> Result<Client, String> {
    start(app, &["dev"]).map_err(|refused| refused.message)
}

/// What a session prints once it answers, or why it does not start.
#[cfg(unix)]
pub(crate) fn started(out: impl std::io::Read) -> Result<(), String> {
    use std::io::{BufRead, Read};
    let mut out = std::io::BufReader::new(out);
    let mut line = String::new();
    let _ = out.read_line(&mut line);
    if matches!(line.trim(), "ready" | "attached") {
        return Ok(());
    }
    let _ = out.read_to_string(&mut line);
    Err(line.trim().into())
}

pub fn press(request: &Request) -> Outcome {
    run(request, |r, client| match (r.host, r.string("action")) {
        (Some("macos"), Some(name)) => Err(explained(
            ids::SESSION_REFUSED,
            format!(
                "macOS cannot press the named action `{name}`. Omit --action for a default press."
            ),
        )),
        (Some(host), None) => step(client, host, Record::Press(target(r).into())),
        (Some(host), Some(name)) => {
            let (test_id, name) = (target(r).into(), name.into());
            step(client, host, Record::Action { test_id, name })
        }
        (None, name) => {
            let mut node = find(client, target(r))?;
            if let Some(name) = name {
                node = crate::test_driver::action_button(client, node, target(r), name)
                    .map_err(|why| explained(ids::SESSION_REFUSED, why))?;
            }
            input(client, Event::Press { node })
        }
    })
}

pub fn type_text(request: &Request) -> Outcome {
    let text = request.string("text").unwrap_or_default().to_string();
    run(request, |r, client| match r.host {
        Some(host) => {
            let test_id = target(r).into();
            step(client, host, Record::Type { test_id, text })
        }
        None => {
            let node = find(client, target(r))?;
            input(client, Event::Text { node, text })
        }
    })
}

/// Scroll only a container; the answer states its clamped position.
pub fn scroll(request: &Request) -> Outcome {
    use exact_engine_api::ScrollMotion;
    let pixels = |value: &str| value.parse::<f64>().ok().filter(|n| n.is_finite());
    let usage = "give `--to start|end|<px>` or `--by <px>`";
    let to = request.string("to");
    let by = request.string("by");
    if let Some(duration_ms) = request.integer("drag-ms") {
        let distance = by.and_then(pixels).filter(|n| *n != 0.);
        let (Some("ios"), None, Some(by)) = (request.host, to, distance) else {
            return conflicting(
                "Use `scroll ios <test-id> --by <nonzero distance> --drag-ms <ms>`.",
            );
        };
        return run(request, |r, client| {
            let test_id = target(r).into();
            let duration_ms = duration_ms as u32;
            step(
                client,
                "ios",
                Record::Drag {
                    test_id,
                    by,
                    horizontal: None,
                    duration_ms,
                },
            )
        });
    }
    let motion = match (to, by) {
        (Some("start"), None) => ScrollMotion::Start,
        (Some("end"), None) => ScrollMotion::End,
        (Some(px), None) => match pixels(px) {
            Some(n) => ScrollMotion::Offset(n),
            None => return conflicting(usage),
        },
        (None, Some(px)) => match pixels(px) {
            Some(n) => ScrollMotion::By(n),
            None => return conflicting("give a finite pixel count with `--by`"),
        },
        _ => return conflicting(usage),
    };
    run(request, |r, client| {
        if let Some(host) = r.host {
            let test_id = target(r).into();
            return step(client, host, Record::Scroll { test_id, motion });
        }
        let node = find(client, target(r))?;
        let event = Event::Scroll {
            node,
            motion,
            position: None,
        };
        input(client, event)
            .map_err(|d| d.actual(format!("`{}` must be a scroll container", target(r))))
    })
}

/// The session's seek clock moves only on this input.
pub fn clock(request: &Request) -> Outcome {
    let by_ms = match target(request) {
        "settle" => None,
        word => match word.strip_prefix('+').and_then(|n| n.parse::<u64>().ok()) {
            Some(ms) if ms <= 9007199254740991 => Some(ms as f64),
            _ => return conflicting("give `+<ms>` or `settle`"),
        },
    };
    run(request, |r, client| {
        if let Some(host) = r.host {
            return step(client, host, Record::Clock { by_ms });
        }
        input(client, Event::Clock { by_ms })
    })
}

pub fn back(request: &Request) -> Outcome {
    run(request, |r, client| match r.host {
        Some(host) => step(client, host, Record::Back),
        None => input(client, Event::Back),
    })
}

pub fn show(request: &Request) -> Outcome {
    use crate::api::selection::{Absence, Query, Selection};
    run(request, |r, client| {
        let missing = || {
            explained(
                ids::SESSION_NO_TARGET,
                format!("no node has test id `{}`", target(r)),
            )
        };
        let (texts, selected) = if let Some(host) = r.host {
            let Hosted::Texts(texts) = on(client, host, Record::Texts(target(r).into()))? else {
                return Err(internal("the host did not answer its texts"));
            };
            if texts.is_empty() && r.target.is_some() {
                return Err(missing());
            }
            let selected = (!matches!(host, "ios" | "macos"))
                .then(|| selection::ask_selection(r, client, Query::Current))
                .transpose()?;
            (texts, selected)
        } else {
            let (texts, selected) = ask(
                client,
                Op::Show(r.target.clone()),
                pick!(Answer::Shown, shown => shown),
            )?
            .map_err(|error| explained(ids::SESSION_REFUSED, error))?
            .ok_or_else(missing)?;
            (texts, Some(selected))
        };
        let mut text = format!("{}\n", texts.join("\n"));
        let mut result = json!({ "target": target(r), "texts": texts });
        if let Some(selected) = selected {
            if selected
                != (Selection::Absent {
                    reason: Absence::Unselected,
                })
            {
                text.push_str(&selection::describe(&selected));
                text.push('\n');
            }
            result["selection"] = json!(selected);
        }
        result["checkpoint"] = json!(client.checkpoint());
        Ok(Outcome::new(result, text))
    })
}

fn conflicting(message: &str) -> Outcome {
    Outcome::refused(vec![explained(ids::SESSION_CONFLICTING_ARGUMENTS, message)])
}

pub fn inspect(request: &Request) -> Outcome {
    run(request, |r, client| {
        let subject = selection::subject(r, client)?;
        let observed = lookup::site(r, client, &subject, r.flag("text-lines"))?;
        lookup::inspection(r, client, &subject, observed)
    })
}

fn edit_outcome(client: &Client, edit: String, diff: Vec<String>, mut fields: Value) -> Done {
    let text = format!("{}\n", diff.join("\n"));
    fields["checkpoint"] = json!(client.checkpoint());
    fields["diff"] = json!(diff);
    fields["edit"] = Value::String(edit);
    Ok(Outcome::new(fields, text))
}

fn host_edit(client: &Client, host: &str, op: Op) -> Done {
    let token = matches!(op, Op::EditHostToken { .. });
    let undo = matches!(op, Op::UndoHost { .. });
    let reply = asked(client, Some(host), op, Ok)?;
    let Answer::Edited {
        host,
        edit,
        diff,
        design,
        place,
        undid,
    } = reply
    else {
        return Err(match reply {
            Answer::Host(value) => other(host_answer(value)?),
            answer => unexpected(answer),
        });
    };
    let fields = match (host_answer(host)?, place, undid) {
        (Hosted::StyleSet(applied) | Hosted::TokenSet(applied), Some(place), Some(undid))
            if undo =>
        {
            json!({ "applied": applied, "place": place, "undid": undid })
        }
        (Hosted::TokenSet(applied), _, _) if token => {
            json!({ "applied": applied, "design": design })
        }
        (Hosted::StyleSet(applied), Some(place), _) if !token && !undo => {
            json!({ "applied": applied, "place": place })
        }
        (answer, _, _) => return Err(other(answer)),
    };
    edit_outcome(client, edit, diff, fields)
}

pub fn set_token(request: &Request) -> Outcome {
    let value = request.string("value").unwrap_or_default().to_string();
    run(request, |r, client| {
        let name = target(r).to_string();
        let step = r.string("step").map(String::from);
        let range = r.string("in").map(|bounds| exact_session_host::DialRange {
            bounds: bounds.into(),
            step: step.clone(),
        });
        if range.is_none() && step.is_some() {
            return Err(explained(
                ids::SESSION_REFUSED,
                format!("`{name}`: supply --in low..high with --step"),
            ));
        }
        if range.is_some() && !r.host.is_some_and(crate::is_web) {
            return Err(explained(
                ids::SESSION_REFUSED,
                format!("`{name}`: use set-token web to supply a dial range"),
            ));
        }
        if let Some(host) = r.host {
            let op = Op::EditHostToken {
                host: host.into(),
                name,
                value,
                range,
            };
            return host_edit(client, host, op);
        }
        match ask(client, Op::EditToken { name, value }, Ok)? {
            Answer::TokenEdited { diff, design, edit } => {
                edit_outcome(client, edit, diff, json!({ "design": design }))
            }
            Answer::Verdict(v) => Err(engine_refused("the question", v)),
            answer => Err(unexpected(answer)),
        }
    })
}

/// A typed edit (LLP 1172.025 A2a): checked before any host is asked, then taken by the
/// engine (by replay) or by the named host, and written to the app's source once; prints
/// the source's changed lines.
pub fn set_style(request: &Request) -> Outcome {
    let property = request.string("property").unwrap_or_default();
    run(request, |r, client| {
        let value = match (r.string("value"), r.flag("remove")) {
            (Some(value), false) => StyleChange::Set(value.into()),
            (None, true) => StyleChange::Remove,
            _ => {
                return Err(explained(
                    ids::SESSION_REFUSED,
                    "Use exactly one of --value and --remove.",
                ))
            }
        };
        let op = Op::EditStyle {
            host: r.host.map(String::from),
            test_id: r.target.clone(),
            property: property.into(),
            value,
            expect: r.string("expect").map(String::from),
        };
        if let Some(host) = r.host {
            return host_edit(client, host, op);
        }
        let edited = ask(client, op, pick!(Answer::StyleEdited, e => e))?;
        let api::EditedStyle { diff, edit, place } = edited.map_err(|diagnostic| *diagnostic)?;
        let fields = json!({ "applied": exact_session_host::Applied::Replayed, "place": place });
        edit_outcome(client, edit, diff, fields)
    })
}

pub fn undo(request: &Request) -> Outcome {
    let cwd = &request.cwd;
    let client = crate::id(cwd)
        .and_then(|id| Client::connect(&cwd.join(".exact").join(id)))
        .map_err(|_| app(request).err().unwrap_or_else(not_running));
    acted(request, client, |client| {
        let host = request.host.unwrap_or("web");
        let op = Op::UndoHost {
            host: host.into(),
            expect: request.string("expect").map(String::from),
        };
        host_edit(client, host, op)
    })
}

pub fn reopen(request: &Request) -> Outcome {
    run(request, |r, client| {
        let (checkpoint, host) = (target(r).to_string(), r.host.map(String::from));
        let op = match host {
            Some(host) => Op::ReopenHost { host, checkpoint },
            None => Op::Reopen(checkpoint),
        };
        let (url, text_verified) = asked(client, r.host, op, |answer| match answer {
            Answer::Url(url) => Ok((url, None)),
            Answer::ReopenedHost { url, text_verified } => Ok((url, Some(text_verified))),
            other => Err(other),
        })?;
        let checkpoint = client.checkpoint();
        let mut text = format!("{url} at {checkpoint}\n");
        let mut result = json!({ "checkpoint": checkpoint, "url": url });
        if let Some(verified) = text_verified {
            result["text_verified"] = json!(verified);
            if !verified {
                text.push_str("Text was not verified for this checkpoint.\n");
            }
        }
        Ok(Outcome::new(result, text))
    })
}

/// The value a style property resolves to on a node, from what the host presents, or from
/// the engine's resolved scene. It serves `set-token`, so a host that refuses that verb
/// refuses this read by naming it.
pub fn style(request: &Request) -> Outcome {
    style_reader::read(request, false)
}

/// End the session, or close one host alone: the given one, or the device the target names,
/// such as `ios#2`. A host's refusal to close is a finding, beside the hosts that closed.
pub fn close(request: &Request) -> Outcome {
    if let (Some(host), Some(device)) = (request.host, &request.target) {
        return conflicting(&format!("Name one of `{host}` and `{device}` to close."));
    }
    run(request, |r, client| {
        let named = r.host.or(r.target.as_deref());
        let op = named.map_or(Op::Close, |host| Op::Host {
            host: host.into(),
            record: json!(Record::Close),
        });
        let (ended, left) = asked(client, named, op, |a| match a {
            Answer::Closed(hosts) => Ok((hosts, api::Ended::default())),
            Answer::Unsaved { hosts, ended } => Ok((hosts, ended)),
            other => Err(other),
        })?;
        let (mut closed, mut refused) = (vec![], vec![]);
        for (host, answer) in ended {
            match host_answer(answer) {
                Ok(Hosted::Closed) => closed.push(host),
                Ok(answered) => refused.push(other(answered).host_fact(host, "it did not close")),
                Err(d) => refused.push(d.host_fact(host, "it did not close")),
            }
        }
        let session = ["closed", "running"][named.is_some() as usize];
        if named.is_none() && !client.checkpoint().is_empty() {
            closed.push(exact_session_host::ENGINE.into());
        }
        let text = format!("closed {:?}; the session is {session}\n", closed);
        let mut result = json!({ "closed": closed, "session": session, "unsaved": left.unsaved });
        if left.unstored_replies > 0 {
            result["unstored_replies"] = json!(left.unstored_replies);
        }
        if let Some(why) = &left.store_close {
            result["store_close"] = json!(why);
        }
        refused.extend(not_saved(&left));
        if refused.is_empty() {
            return Ok(Outcome::new(result, text));
        }
        result["checkpoint"] = json!(client.checkpoint());
        let refused = Outcome::refused(refused);
        Ok(Outcome { result, ..refused })
    })
}

/// The session's name: its directory's, which qualifies its tickets for `why`.
fn session_name(r: &Request) -> String {
    let dir = crate::default_dir(&r.cwd).ok();
    let name = dir.as_deref().and_then(Path::file_name);
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The record of the last turn, the turn a checkpoint ends at, or every turn after it, as
/// lines (LLP 1172.025 A3). It reads; it moves no checkpoint.
pub fn turns_recorded(request: &Request) -> Outcome {
    if request.host.is_some()
        || request.string("frames").is_some()
        || request.string("scroll").is_some()
    {
        return frames::record(request);
    }
    run(request, |r, client| {
        let range = match (r.target.clone(), r.flag("since")) {
            (None, false) => Range::Last,
            (at, true) => Range::Since(at),
            (Some(at), false) => Range::At(at),
        };
        let turns = ask(client, Op::Record(range), pick!(Answer::Record, t => t))?;
        let text: String = turns.iter().map(|t| t.to_string()).collect();
        let result = json!({ "checkpoint": client.checkpoint(), "session": session_name(r), "text": text, "turns": turns });
        Ok(Outcome::new(result, text))
    })
}

/// Why a request or a state path is as it is, answered from the record.
pub fn why(request: &Request) -> Outcome {
    if request.string("property").is_some() {
        return style_reader::read(request, true);
    }
    run(request, |r, client| {
        let subject = target(r).to_string();
        let answered = ask(client, Op::Why(subject.clone()), pick!(Answer::Why, w => w))?;
        let why = answered.map_err(|e| explained(ids::SESSION_WHY_UNANSWERED, e))?;
        let text = why.to_string();
        let (checkpoint, session) = (client.checkpoint(), session_name(r));
        let result = json!({ "checkpoint": checkpoint, "session": session, "subject": subject, "text": text, "why": why });
        Ok(Outcome::new(result, text))
    })
}

#[path = "studio_cli.rs"]
mod studio;
pub use studio::{checkpoint, studio};

/// Every machine lease, read without reclaiming or touching its resource.
pub fn leases(_: &Request) -> Outcome {
    let result = exact_session_host::lease::Registry::machine().and_then(|r| r.list());
    match result {
        Err(e) => Outcome::refused(vec![explained(ids::SESSION_REFUSED, e)]),
        Ok(leases) => {
            let text = leases
                .iter()
                .map(|l| {
                    format!(
                        "{}; taken {}; expiry {}; alive {}\n",
                        l.contention(),
                        l.taken_at_ms,
                        l.expires_at_ms
                            .map_or("until released".into(), |e| e.to_string()),
                        l.alive
                    )
                })
                .collect::<String>();
            Outcome::new(json!({"leases": leases}), text)
        }
    }
}

/// Report progress while waiting for the verdict (LLP 1172.010 E5).
const WALK_PROGRESS_MS: u64 = 5_000;

// StartVerify replaces any ongoing walk, so check on the same connection first.
fn check_verifier(client: &Client) -> Result<(), Diagnostic> {
    let path = std::env::current_exe().map_err(|e| internal(&e.to_string()))?;
    let why = match client.call(Op::VerifierExecutable { path }) {
        Ok(Answer::VerifierExecutable(true)) => return Ok(()),
        Ok(Answer::VerifierExecutable(false)) => "the app's session runs another build of Exact",
        // A session of an earlier Exact does not know the question.
        Err(r) if r.code == Code::Malformed => {
            "the app's session cannot confirm that it runs this build of Exact"
        }
        Err(r) => return Err(refused(r)),
        Ok(answer) => return Err(unexpected(answer)),
    };
    let fix = Fix::command(
        "When the session can end, close it and retry verification",
        Applicability::None,
        ["exact", "close"],
    );
    Err(record(ids::SESSION_REFUSED, why, fix))
}

/// Only `--handle` can succeed before the walk has a verdict (LLP 1172.025 A8).
pub fn verify(request: &Request) -> Outcome {
    let platform = match target_platform(request) {
        Ok(platform) => platform.map(str::to_owned),
        Err(refusal) => return Outcome::refused(vec![refusal]),
    };
    let connected = app(request).and_then(|app| start(&app, &["verify"]));
    acted(request, connected, |client| {
        check_verifier(client)?;
        let op = Op::StartVerify(api::VerifyRequest {
            depth: request.integer("depth").map(|d| d as u32),
            states: request.integer("states").map(|n| n as u64),
            merge: request.string("merge").map(String::from),
            platform,
            offline_images: offline_images(),
            settings: contract::environment_settings(&request.cwd),
        });
        let info = ask(client, op, pick!(Answer::Handle, h => h))?;
        if request.flag("handle") {
            return Ok(handle_outcome(info, client.checkpoint()));
        }
        let started = Instant::now();
        loop {
            match wait_handle(client, info.handle.clone(), WALK_PROGRESS_MS) {
                Err(d) if d.id == ids::SESSION_WAIT_MISSED.name => {
                    let seconds = started.elapsed().as_secs();
                    // A closed stderr must not cost the caller its receipt.
                    let _ = writeln!(
                        std::io::stderr(),
                        "exact verify: {} still running ({seconds} s)",
                        info.handle
                    );
                }
                done => return done,
            }
        }
    })
}

fn handle_outcome(info: crate::api::WorkHandle, checkpoint: String) -> Outcome {
    let text = format!(
        "{}: {} {} {} ({} ms)\n",
        info.handle, info.kind, info.host, info.stage, info.stage_elapsed_ms
    );
    Outcome::new(json!({"checkpoint": checkpoint, "handle": info}), text)
}

fn wait_handle(client: &Client, handle: String, within_ms: u64) -> Done {
    let done = ask(
        client,
        Op::WaitHandle { handle, within_ms },
        pick!(Answer::OpenDone, d => d),
    )?;
    let refused = done.result.is_null() && !done.findings.is_empty();
    let result = match refused {
        true => json!({ "checkpoint": client.checkpoint() }),
        false => done.result,
    };
    Ok(Outcome {
        result,
        text: done.text,
        findings: done.findings,
        ..Outcome::default()
    })
}

pub fn handles(request: &Request) -> Outcome {
    run(request, |_, client| {
        let handles = ask(client, Op::Handles, pick!(Answer::Handles, h => h))?;
        let text = handles
            .iter()
            .map(|h| {
                format!(
                    "{}: {} {} {} {} ({} ms)\n",
                    h.handle, h.kind, h.host, h.state, h.stage, h.stage_elapsed_ms
                )
            })
            .collect::<String>();
        Ok(Outcome::new(
            json!({"checkpoint": client.checkpoint(), "handles": handles}),
            text,
        ))
    })
}

/// The open transaction's one implementation; both CLI forms read its stored answer.
pub(crate) fn open_host(
    hosts: &mut crate::hosts::Running,
    host: &str,
    url: String,
    live: bool,
    dir: &Path,
) -> crate::api::OpenVerdict {
    let first_live = live && !hosts.live(host);
    let mut on = |r| -> Result<Hosted, Diagnostic> {
        let answer = hosts.drive(host, r).map_err(|r| {
            let d = refused(r);
            if d.id == ids::CLI_HOST_UNSUPPORTED.name {
                d.host_fact(host, "the session holds no host by this name")
            } else {
                d
            }
        })?;
        answer.result.map_err(|d| *d)
    };
    let result = (|| {
        // A read launches a held host. A new live host has no prior requests.
        let before: Vec<_> = if first_live {
            vec![]
        } else if let Hosted::Requests(work) = on(Record::Requests)? {
            work.iter().map(|w| w.capability.ticket).collect()
        } else {
            return Err(internal("no requests"));
        };
        if !first_live {
            exact_session_host::stage::write(dir, "first scene").map_err(|e| internal(&e))?;
        }
        let open = if live { Record::OpenLive } else { Record::Open };
        match on(open(url))? {
            Hosted::Opened(Ok(_)) => {}
            Hosted::Opened(Err(r)) => return Err(unrouted(r)),
            answer => return Err(other(answer)),
        }
        let Hosted::Requests(after) = on(Record::Requests)? else {
            return Err(internal("no requests"));
        };
        let released = released_since(&before, &after);
        let (Hosted::Cancelled(cancelled), Hosted::Url(url)) =
            (on(Record::Cancelled)?, on(Record::Url)?)
        else {
            return Err(internal("no URL or cancellations"));
        };
        Ok((url, released, cancelled))
    })();
    if first_live && result.is_err() && hosts.live(host) {
        // A later open must not inherit the live clock of an open that failed.
        hosts.end_host(host);
    }
    let checkpoint = hosts.checkpoint(host);
    let done = match result {
        Ok((url, released, cancelled)) => settled_at(checkpoint, url, released, cancelled),
        Err(d) => Outcome {
            result: json!({"checkpoint": checkpoint}),
            ..Outcome::refused(vec![d])
        },
    };
    crate::api::OpenVerdict {
        result: done.result,
        text: done.text,
        findings: done.findings,
    }
}

#[path = "style.rs"]
mod style_reader;
