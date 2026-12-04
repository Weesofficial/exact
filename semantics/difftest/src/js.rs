//! The web JS target's half (`--js`): the second implementation of Contract
//! (host/web-js, LLP 1071), run headless by `js/drive.mjs` under Bun and
//! compared with the runner line for line.
//!
//! Each distinct program is compiled once by `exact-web-js` (the build's
//! own compiler) and its module bundled with the runtime, in the driver's
//! `--prepare` process; each case runs its program's bundle in a fresh VM
//! context over a small DOM. Its data sources answer from the runner's
//! oracle transcript, synchronously as the runner's do, so a call the JS
//! target makes that the runner did not is a divergence. A program
//! `exact-web-js` refuses is outside the JS target, not a failure.

use crate::observe;
use crate::oracle::Oracle;
use crate::script::{Case, Event};
use exact_plan::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How one case ended on the JS target.
#[derive(Debug, Clone)]
pub enum JsVerdict {
    /// The JS target printed the runner's observation.
    Agree {
        /// The JS observation, retained for property checks.
        js: Vec<String>,
    },
    /// The compiler refused the program (the runner never ran it).
    Refused(String),
    /// The comparison ends before a runner list refusal, or JS cannot run the program.
    Outside {
        why: String,
        /// The JS observation through the last compared step.
        js: Vec<String>,
    },
    /// The observations differ at line `at` (0-based, `#` lines skipped).
    Diverge {
        /// Index of the first difference.
        at: usize,
        /// The runner's observation (with its `#` commentary).
        rust: Vec<String>,
        /// The JS target's (with its `#` commentary).
        js: Vec<String>,
    },
    /// The driver failed on the case.
    Error(String),
}

/// `exact-web-js`, built once (as `leanrun::build` builds the semantics).
pub fn build() -> Result<PathBuf, String> {
    let out = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["build", "-q", "-p", "exact-web-js"])
        .current_dir(repo())
        .output()
        .map_err(|e| format!("cargo build -p exact-web-js: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo build -p exact-web-js failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"));
    Ok(target.join("debug/exact-web-js"))
}

fn repo() -> PathBuf {
    crate::leanrun::project()
        .parent()
        .expect("the repository")
        .to_path_buf()
}

/// `bun`, from `BUN`, `PATH`, or its installer's default place.
pub fn bun() -> PathBuf {
    if let Some(b) = std::env::var_os("BUN") {
        return PathBuf::from(b);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let b = Path::new(&home).join(".bun/bin/bun");
        if b.is_file() {
            return b;
        }
    }
    PathBuf::from("bun")
}

/// A number as the batch carries it: its bits, which JSON cannot lose.
fn number(n: f64) -> String {
    format!("{{\"$\":\"{:016x}\"}}", n.to_bits())
}

fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value as the JS runtime holds it (rt.js `value_`): lists and records
/// are arrays, unit and `none` null, `some(v)` v.
fn value(v: &Value) -> String {
    match v {
        Value::Number(n) => number(*n),
        Value::Bool(b) => b.to_string(),
        v if v.is_str() => string(v.as_str().unwrap_or_default()),
        Value::Option(Some(inner)) => value(inner),
        Value::List(items) | Value::Record(items) => {
            let parts: Vec<String> = items.iter().map(value).collect();
            format!("[{}]", parts.join(","))
        }
        _ => "null".into(),
    }
}

fn event(e: &Event) -> String {
    match e {
        Event::Tap(t) => format!("{{\"tap\":{}}}", string(t)),
        Event::Type(t, s) => format!("{{\"type\":[{},{}]}}", string(t), string(s)),
        Event::Clock(ms) | Event::TestClock(ms) => format!("{{\"clock\":{}}}", number(*ms)),
        Event::Land | Event::InputLand => "{\"land\":true}".into(),
        Event::Answer(source, _) => format!(
            "{{\"answer\":{},\"label\":{}}}",
            string(source),
            string(&e.label())
        ),
        Event::Key(target, chord) => {
            let edges = crate::script::key_press(chord).map(|key| {
                serde_json::json!({
                    "key": key.key, "shiftKey": key.held.shift, "ctrlKey": key.held.ctrl,
                    "altKey": key.held.alt, "metaKey": key.held.meta,
                    "code": key.code, "repeat": key.repeat, "isComposing": key.is_composing
                })
            });
            serde_json::json!({"target": target, "label": e.label(), "key": edges}).to_string()
        }
    }
}

/// What the driver needs of a case the runner ran, but its program: the
/// events, and what the oracle answered and held when the run ended. The
/// oracle is one thread's, so a run is recorded on the thread that made it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded(String);

/// A case the runner has run already: its observation and its record.
pub(crate) type Run<'a> = (&'a [String], &'a Recorded);

/// A case run on the runner, ready for the driver.
struct Ready {
    rust: Vec<String>,
    json: Recorded,
    /// The case's program ([`program_files`]).
    file: PathBuf,
}

/// The runner's `sin` and `cos` of each input the JS target asked for, by
/// `sin:`/`cos:` and the input's bits, as the driver keys them.
type Trig = BTreeMap<String, String>;

impl Ready {
    /// The case's line of the driver's batch, with its `trig` answers.
    fn line(&self, trig: &Trig) -> String {
        let answers: Vec<String> = trig
            .iter()
            .map(|(k, v)| format!("{}:{}", string(k), string(v)))
            .collect();
        let open = self
            .json
            .0
            .strip_suffix('}')
            .expect("the case is an object");
        format!(
            "{open},\"file\":{},\"trig\":{{{}}}}}",
            string(&self.file.display().to_string()),
            answers.join(",")
        )
    }
}

/// Each case's program file: its own where that holds the case's source
/// unchanged (its `use`s resolve there), else the copy in `dir` that every
/// case of that source shares.
fn program_files(cases: &[Case], dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut own: BTreeMap<&Path, Option<String>> = BTreeMap::new();
    let mut copies: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut files = Vec::with_capacity(cases.len());
    for case in cases {
        let unchanged = case.path.as_deref().filter(|p| {
            own.entry(p)
                .or_insert_with(|| std::fs::read_to_string(p).ok())
                .as_deref()
                == Some(case.source.as_str())
        });
        files.push(match (unchanged, copies.get(case.source.as_str())) {
            (Some(p), _) => p.to_path_buf(),
            (None, Some(copy)) => copy.clone(),
            (None, None) => {
                let copy = dir.join(format!("program-{}.contract", copies.len()));
                std::fs::write(&copy, &case.source)
                    .map_err(|e| format!("{}: {e}", copy.display()))?;
                copies.insert(&case.source, copy.clone());
                copy
            }
        });
    }
    Ok(files)
}

/// The runner's half of `case`, whose program is `file`: `run`, where the
/// case has run already, else a run here.
fn prepare(
    case: &Case,
    file: &Path,
    plan: Option<&exact_plan::Plan>,
    run: Option<Run>,
) -> Result<Ready, JsVerdict> {
    if case.prerendered {
        return Err(JsVerdict::Outside {
            why: "a prerendered page: the driver boots the agent's way, every tab panel waiting"
                .into(),
            js: Vec::new(),
        });
    }
    let (rust, json) = match run {
        Some((rust, recorded)) => (rust.to_vec(), recorded.clone()),
        None => {
            let plan = crate::plan_of(case, plan).map_err(JsVerdict::Refused)?;
            let (rust, data) =
                observe::run(plan.clone(), Oracle::for_case(&plan, case), &case.events);
            let recorded = record(&plan, case, &data.expect("the oracle comes back"), &rust);
            (rust, recorded)
        }
    };
    if let Some((_, reason)) = crate::list_boundary(&rust)
        .filter(|(prefix, _)| !prefix.iter().any(|line| line.starts_with("== ")))
    {
        return Err(JsVerdict::Outside {
            why: crate::list_refusal_reason(reason),
            js: Vec::new(),
        });
    }
    Ok(Ready {
        rust,
        json,
        file: file.to_path_buf(),
    })
}

/// The record of `case`'s run on `plan`, which ended with `data`.
pub(crate) fn record(
    plan: &exact_plan::Plan,
    case: &Case,
    data: &Oracle,
    observation: &[String],
) -> Recorded {
    // JS folds due work into its input. Count only complete inputs so a
    // refusal in due work cuts off the input that would run it as well.
    let events = match crate::list_boundary(observation) {
        Some((prefix, _)) => {
            let completed = crate::event_steps(prefix).len().saturating_sub(1);
            &case.events[..completed]
        }
        None => &case.events,
    };
    let answers: Vec<String> = data
        .transcript
        .borrow()
        .iter()
        .map(|c| {
            let args: Vec<String> = c.args.iter().map(|(_, a)| value(a)).collect();
            format!(
                "[{},{},[{}],{}]",
                c.revision,
                string(&c.source),
                args.join(","),
                value(&c.answer.1)
            )
        })
        .collect();
    let facts: Vec<String> = data
        .facts
        .borrow()
        .iter()
        .map(|(name, _, v)| format!("{}:{}", string(name), value(v)))
        .collect();
    let events: Vec<String> = events.iter().map(event).collect();
    // The device's store at launch, and the persisted states whose `store`
    // lines follow the slots (LLP 1116 D5).
    let stored: Vec<String> = data
        .snapshot()
        .iter()
        // Persisted states, which are text
        .map(|(k, v)| format!("{}:{}", string(k), string(&String::from_utf8_lossy(v))))
        .collect();
    let persisted: Vec<String> = plan
        .slots
        .iter()
        .filter(|s| s.is_persisted())
        .map(|s| {
            format!(
                "[{},{}]",
                string(plan.str(s.name)),
                s.persist == exact_plan::PersistScope::Window
            )
        })
        .collect();
    let launch_answers: Vec<_> = case.answers.iter().map(|(name, _)| name.as_str()).collect();
    let changes = case.events.iter().filter_map(|e| match e {
        Event::Answer(name, _) => Some(name.as_str()),
        _ => None,
    });
    let mut host_sources: BTreeSet<_> = data.host_sources().into_iter().collect();
    host_sources.extend(
        launch_answers
            .iter()
            .copied()
            .chain(changes)
            .filter(|s| crate::oracle::platform_source(plan, s)),
    );
    let hosts: Vec<_> = host_sources.into_iter().map(string).collect();
    let launch_answers: Vec<_> = launch_answers.into_iter().map(string).collect();
    let command_types: Vec<String> = data
        .command_types
        .borrow()
        .iter()
        .map(|step| {
            let cmds: Vec<String> = step
                .iter()
                .map(|(name, args)| format!("[{},[{}]]", string(name), args.join(",")))
                .collect();
            format!("[{}]", cmds.join(","))
        })
        .collect();
    let platform_field = case
        .launch
        .platform
        .map(|p| format!(",\"platform\":{}", string(p.name())))
        .unwrap_or_default();
    Recorded(format!(
        "{{\"hostSources\":[{}],\"launchAnswers\":[{}],\"events\":[{}],\"answers\":[{}],\"facts\":{{{}}},\"stored\":{{{}}},\"persisted\":[{}],\"commandTypes\":[{}]{}}}",
        hosts.join(","),
        launch_answers.join(","),
        events.join(","),
        answers.join(","),
        facts.join(","),
        stored.join(","),
        persisted.join(","),
        command_types.join(","),
        platform_field
    ))
}

/// What a driver process printed, and whether it exited well.
struct Ran {
    ok: bool,
    out: String,
    err: String,
}

/// A driver process over its arguments: [`bun_driver`], or a test's stand-in.
type Driver<'a> = &'a (dyn Fn(&[&OsStr]) -> Result<Ran, String> + Sync);

/// `bun js/drive.mjs` over `args`.
fn bun_driver(args: &[&OsStr]) -> Result<Ran, String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("js/drive.mjs");
    let out = Command::new(bun())
        .arg(&script)
        .args(args)
        .output()
        .map_err(|e| format!("bun {}: {e} (is Bun installed?)", script.display()))?;
    Ok(Ran {
        ok: out.status.success(),
        out: String::from_utf8_lossy(&out.stdout).into_owned(),
        err: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// One driver process over `input`, written to `file`: the line it prints
/// for each of the input's `count` programs or cases.
fn driven(
    driver: Driver,
    flag: Option<&str>,
    file: &Path,
    input: String,
    count: usize,
) -> Result<Vec<String>, String> {
    std::fs::write(file, input).map_err(|e| format!("{}: {e}", file.display()))?;
    let args: Vec<&OsStr> = flag
        .map(OsStr::new)
        .into_iter()
        .chain([file.as_os_str()])
        .collect();
    let ran = driver(&args)?;
    let lines: Vec<String> = ran.out.lines().map(str::to_string).collect();
    if !ran.ok || lines.len() != count {
        return Err(format!(
            "{}: the driver printed {} of {count} {}:\n{}",
            file.display(),
            lines.len(),
            if flag.is_some() { "programs" } else { "cases" },
            ran.err
        ));
    }
    Ok(lines)
}

/// The driver's `--prepare` process over `files`, working in `dir`: each
/// file's line, which names its bundle or says why it has none.
fn bundle(
    driver: Driver,
    compiler: &Path,
    dir: &Path,
    files: &[&Path],
) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let names: Vec<String> = files
        .iter()
        .map(|f| string(&f.display().to_string()))
        .collect();
    let spec = format!(
        "{{\"compiler\":{},\"work\":{},\"files\":[{}]}}",
        string(&compiler.display().to_string()),
        string(&dir.display().to_string()),
        names.join(",")
    );
    driven(
        driver,
        Some("--prepare"),
        &dir.join("programs.json"),
        spec,
        files.len(),
    )
}

/// A driver line's field `name`: its strings (`lines`), or its one string
/// (`outside`, `error`).
fn field(line: &serde_json::Value, name: &str) -> Option<Vec<String>> {
    match line.get(name)? {
        serde_json::Value::String(s) => Some(vec![s.clone()]),
        serde_json::Value::Array(items) => Some(
            items
                .iter()
                .map(|i| i.as_str().unwrap_or_default().to_string())
                .collect(),
        ),
        _ => None,
    }
}

fn verdict(rust: &[String], text: &str) -> JsVerdict {
    // The JS module exposes no commit trace. Compare configurations and
    // outcomes, omitting `ran` lines on both sides (LLP 1148 D3), with the
    // runner's `due` steps folded into their inputs', as the JS target
    // prints them.
    let (rust, list) = match crate::list_boundary(rust) {
        Some((prefix, reason)) => (prefix, Some(crate::list_refusal_reason(reason))),
        None => (rust, None),
    };
    let rust = crate::fold_due(rust);
    let line: serde_json::Value = match serde_json::from_str(text) {
        Ok(l) => l,
        Err(e) => return JsVerdict::Error(format!("{e}: {text}")),
    };
    let line = &line;
    if let Some(why) = field(line, "outside") {
        return JsVerdict::Outside {
            why: why.concat(),
            js: Vec::new(),
        };
    }
    let Some(js) = field(line, "lines") else {
        return JsVerdict::Error(
            field(line, "error").map_or_else(|| text.to_string(), |e| e.concat()),
        );
    };
    let mut js: Vec<String> = js.into_iter().filter(|l| !l.starts_with("ran ")).collect();
    if list.is_some() {
        js.truncate(crate::step_prefix(&js, &rust).len());
    }
    let compared = |l: &String| {
        !l.starts_with('#') && !l.starts_with("ran ") && l != "untraced configuration moved"
    };
    let keep =
        |v: &[String]| -> Vec<String> { v.iter().filter(|l| compared(l)).cloned().collect() };
    // A question the runner never asked shows as a `#` note; it counts only
    // where the lines differ (inside a commit both refuse, the order of
    // what each evaluates before refusing is not observable).
    let first = crate::first_difference(&keep(&rust), &keep(&js));
    if let Some(why) = list.filter(|_| first.is_none()) {
        return JsVerdict::Outside { why, js };
    }
    match first {
        None => JsVerdict::Agree { js },
        Some(at) => JsVerdict::Diverge {
            at,
            rust: rust
                .into_iter()
                .filter(|l| !l.starts_with("ran ") && l != "untraced configuration moved")
                .collect(),
            js,
        },
    }
}

/// The `sin:`/`cos:` inputs a driver line says the JS target asked for and
/// the harness has not answered.
fn asked(text: &str) -> Vec<String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|l| field(&l, "asked"))
        .unwrap_or_default()
}

/// The runner's answer for a driver's `sin:<bits>` or `cos:<bits>` key, as
/// its bits: `exact_motion::math`, the runner's pinned libm.
fn libm(key: &str) -> Option<String> {
    let (f, bits) = key.split_once(':')?;
    let x = f64::from_bits(u64::from_str_radix(bits, 16).ok()?);
    let y = match f {
        "sin" => exact_motion::math::sin(x),
        "cos" => exact_motion::math::cos(x),
        _ => return None,
    };
    Some(format!("{:016x}", y.to_bits()))
}

/// How many times a case is driven at most while it asks for `sin` or
/// `cos` of inputs not yet answered: each drive answers the inputs the one
/// before it reached, so a chain of `n` trig results takes `n + 1`. A case
/// still asking after the last is a driver error, never scored.
const TRIG_ROUNDS: usize = 32;

/// Run `cases` on the runner and the JS target, `batch` cases per driver
/// process, the processes side by side (`DIFFTEST_JOBS`, as [`crate::check`]).
pub fn check(
    compiler: &Path,
    cases: &[Case],
    batch: usize,
    tag: &str,
) -> Result<Vec<JsVerdict>, String> {
    check_with(compiler, cases, batch, tag, None)
}

/// [`check`] over `plan`, where every case is the one program it compiles
/// to ([`crate::plan_of`]).
pub fn check_with(
    compiler: &Path,
    cases: &[Case],
    batch: usize,
    tag: &str,
    plan: Option<&exact_plan::Plan>,
) -> Result<Vec<JsVerdict>, String> {
    check_driven(&bun_driver, compiler, cases, batch, tag, plan, None)
}

/// [`check`] of cases the runner has run already, `runs` by case: the JS
/// target is compared with those runs, and the runner runs nothing here.
pub(crate) fn check_recorded(
    compiler: &Path,
    cases: &[Case],
    runs: &[Run],
    batch: usize,
    tag: &str,
) -> Result<Vec<JsVerdict>, String> {
    check_driven(&bun_driver, compiler, cases, batch, tag, None, Some(runs))
}

fn check_driven(
    driver: Driver,
    compiler: &Path,
    cases: &[Case],
    batch: usize,
    tag: &str,
    plan: Option<&exact_plan::Plan>,
    runs: Option<&[Run]>,
) -> Result<Vec<JsVerdict>, String> {
    let root = crate::work_dir()
        .join("js")
        .join(format!("{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let (batch, jobs) = (batch.max(1), crate::jobs());
    let files = program_files(cases, &root)?;
    let prepared = crate::side_by_side(cases.len(), jobs, |i| {
        prepare(&cases[i], &files[i], plan, runs.map(|r| r[i]))
    });
    // Each program a ready case runs is compiled and bundled once, at most
    // `batch` programs to a process.
    let mut seen = BTreeSet::new();
    let programs: Vec<&Path> = prepared
        .iter()
        .flatten()
        .map(|r| r.file.as_path())
        .filter(|f| seen.insert(*f))
        .collect();
    let groups: Vec<&[&Path]> = programs.chunks(batch).collect();
    let mut bundles: BTreeMap<&Path, String> = BTreeMap::new();
    for (k, lines) in crate::side_by_side(groups.len(), jobs, |k| {
        bundle(
            driver,
            compiler,
            &root.join(format!("programs-{k}")),
            groups[k],
        )
    })
    .into_iter()
    .enumerate()
    {
        bundles.extend(groups[k].iter().copied().zip(lines?));
    }
    let chunks: Vec<Vec<&Ready>> = prepared
        .chunks(batch)
        .map(|chunk| chunk.iter().flatten().collect())
        .collect();
    let mut driven = crate::side_by_side(chunks.len(), jobs, |b| {
        run_chunk(driver, &root.join(b.to_string()), &bundles, &chunks[b])
    })
    .into_iter()
    .collect::<Result<Vec<_>, String>>()?
    .into_iter()
    .flatten();
    Ok(prepared
        .iter()
        .map(|p| match p {
            Ok(_) => driven.next().expect("a verdict for each ready case"),
            Err(v) => v.clone(),
        })
        .collect())
}

/// Drive `ready`, one batch, whose programs `bundles` holds the driver's
/// lines for: each case's verdict.
fn run_chunk(
    driver: Driver,
    dir: &Path,
    bundles: &BTreeMap<&Path, String>,
    ready: &[&Ready],
) -> Result<Vec<JsVerdict>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let files: BTreeSet<&Path> = ready.iter().map(|r| r.file.as_path()).collect();
    let programs: Vec<&str> = files.iter().map(|f| bundles[f].as_str()).collect();
    // Drive every case, then again each that asked for `sin` or `cos` of an
    // input the harness had not answered, with those answered.
    let mut trig: Vec<Trig> = vec![Trig::new(); ready.len()];
    let mut lines: Vec<String> = vec![String::new(); ready.len()];
    let mut pending: Vec<usize> = (0..ready.len()).collect();
    for _ in 0..TRIG_ROUNDS {
        if pending.is_empty() {
            break;
        }
        let cases: Vec<String> = pending.iter().map(|&i| ready[i].line(&trig[i])).collect();
        let batch = format!(
            "{{\"programs\":[{}],\"cases\":[{}]}}",
            programs.join(","),
            cases.join(",\n")
        );
        let driven = driven(driver, None, &dir.join("batch.json"), batch, pending.len())?;
        let mut again = Vec::new();
        for (&i, line) in pending.iter().zip(driven) {
            let keys = asked(&line);
            lines[i] = line;
            if keys.is_empty() {
                continue;
            }
            for k in keys {
                if let Some(v) = libm(&k) {
                    trig[i].insert(k, v);
                }
            }
            again.push(i);
        }
        pending = again;
    }
    Ok(ready
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if pending.contains(&i) {
                JsVerdict::Error(format!(
                    "sin or cos inputs still unanswered after {TRIG_ROUNDS} drives: {}",
                    asked(&lines[i]).join(" ")
                ))
            } else {
                verdict(&r.rust, &lines[i])
            }
        })
        .collect())
}

/// Shrink a case diverging on the JS target: drop events while it still
/// diverges, one driver process per round.
pub fn shrink(compiler: &Path, case: &Case, tag: &str) -> Result<Case, String> {
    let mut best = case.clone();
    loop {
        if best.events.is_empty() {
            return Ok(best);
        }
        let candidates: Vec<Case> = (0..best.events.len())
            .map(|i| {
                let mut c = best.clone();
                c.events.remove(i);
                c
            })
            .collect();
        let verdicts = check(compiler, &candidates, usize::MAX, tag)?;
        match candidates
            .into_iter()
            .zip(verdicts)
            .find(|(_, v)| matches!(v, JsVerdict::Diverge { .. }))
        {
            Some((c, _)) => best = c,
            None => return Ok(best),
        }
    }
}

/// Print every case the JS target did not agree on, keeping a reproduction
/// (shrunk first when `shrinking`), and the summary; whether the run passed.
/// `lean` says, by case, whether the semantics agreed with the runner.
pub fn report(
    compiler: &Path,
    cases: &[Case],
    verdicts: &[JsVerdict],
    lean: Option<&[bool]>,
    shrinking: bool,
    verbose_outside: bool,
    strict_refusals: bool,
) -> Result<bool, String> {
    let (mut agree, mut diverge, mut outside, mut refused, mut errors) = (0, 0, 0, 0, 0);
    let dir = crate::work_dir().join("failures");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (i, (case, v)) in cases.iter().zip(verdicts).enumerate() {
        match v {
            JsVerdict::Agree { .. } => agree += 1,
            JsVerdict::Refused(e) => {
                refused += 1;
                if strict_refusals {
                    println!("REFUSED {}: {e}", case.name);
                }
            }
            JsVerdict::Outside { why, .. } => {
                outside += 1;
                if verbose_outside {
                    println!(
                        "OUTSIDE-JS {}: {}",
                        case.name,
                        why.lines().next().unwrap_or_default()
                    );
                }
            }
            JsVerdict::Error(e) => {
                errors += 1;
                println!("ERROR-JS {}: {e}", case.name);
            }
            JsVerdict::Diverge { at, rust, js } => {
                diverge += 1;
                let (case, rust, js, at) = if shrinking {
                    let c = shrink(compiler, case, &format!("shrink-{i}"))?;
                    match check(
                        compiler,
                        std::slice::from_ref(&c),
                        1,
                        &format!("shrunk-{i}"),
                    )?
                    .pop()
                    {
                        Some(JsVerdict::Diverge { at, rust, js }) => (c, rust, js, at),
                        _ => (case.clone(), rust.clone(), js.clone(), *at),
                    }
                } else {
                    (case.clone(), rust.clone(), js.clone(), *at)
                };
                let stem = dir.join(format!("{}-js-{i}", std::process::id()));
                let events: Vec<String> = case.events.iter().map(Event::label).collect();
                let _ = std::fs::write(stem.with_extension("contract"), &case.source);
                let _ = std::fs::write(stem.with_extension("events"), events.join("\n"));
                let _ = std::fs::write(stem.with_extension("rust.txt"), rust.join("\n"));
                let _ = std::fs::write(stem.with_extension("js.txt"), js.join("\n"));
                let nth = |v: &[String]| {
                    v.iter()
                        .filter(|l| !l.starts_with('#'))
                        .nth(at)
                        .cloned()
                        .unwrap_or_else(|| "<end>".into())
                };
                let why: String = js
                    .iter()
                    .filter(|l| l.starts_with('#'))
                    .take(3)
                    .map(|l| format!("\n  js {l}"))
                    .collect();
                let semantics = match lean.map(|l| l[i]) {
                    Some(true) => "\n  lean: agrees with the runner",
                    Some(false) => "\n  lean: does not agree with the runner either",
                    None => "",
                };
                println!(
                    "DIVERGE-JS {} at line {at}:\n  rust: {}\n  js:   {}{why}{semantics}\n  kept: {}.{{contract,events,rust.txt,js.txt}}",
                    case.name,
                    nth(&rust),
                    nth(&js),
                    stem.display()
                );
            }
        }
    }
    println!(
        "difftest js: {} cases: {agree} agree, {diverge} diverge, {outside} outside the JS target, {refused} refused by the compiler, {errors} driver errors",
        cases.len()
    );
    Ok(diverge == 0 && errors == 0 && (!strict_refusals || refused == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_refusals_fail_js_report_while_non_strict_allows_them() {
        let case = Case {
            name: "corpus/broken.contract:test".into(),
            seed: None,
            path: None,
            source: String::new(),
            events: Vec::new(),
            answers: Vec::new(),
            stored: false,
            launch: Default::default(),
            prerendered: false,
        };
        let verdicts = [JsVerdict::Refused("syntax error".into())];
        assert!(!report(
            Path::new("/unused"),
            std::slice::from_ref(&case),
            &verdicts,
            None,
            false,
            true,
            true,
        )
        .unwrap());
        assert!(report(
            Path::new("/unused"),
            std::slice::from_ref(&case),
            &verdicts,
            None,
            false,
            true,
            false,
        )
        .unwrap());
    }

    #[test]
    fn agreeing_js_observations_are_retained_for_always_checks() {
        let lines = vec![
            "== boot".into(),
            "outcome ok".into(),
            "slot ready true".into(),
            "== tap \"go\"".into(),
            "ran handler go ok".into(),
            "outcome ok".into(),
            "slot ready false".into(),
        ];
        let json = serde_json::json!({ "lines": lines.iter().filter(|l: &&String| !l.starts_with("ran ")).collect::<Vec<_>>() });
        let JsVerdict::Agree { js } = verdict(&lines, &json.to_string()) else {
            panic!("configurations agree")
        };
        let properties =
            contract::properties("always \"ready stays\"\n  expect state ready stays true\n")
                .unwrap();
        let report = crate::property::evaluate(&properties, &js);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].step, 1);
    }

    #[test]
    fn verdict_ignores_untraced_configuration_moved_marker() {
        let rust = vec![
            "== boot".into(),
            "outcome ok".into(),
            "== land".into(),
            "outcome ok".into(),
            crate::observe::OMITTED_COMMIT.into(),
            "untraced configuration moved".into(),
            "slot playing true".into(),
        ];
        let json = serde_json::json!({
            "lines": ["== boot", "outcome ok", "== land", "outcome ok", "slot playing true"]
        });
        assert!(matches!(
            verdict(&rust, &json.to_string()),
            JsVerdict::Agree { .. }
        ));
    }

    /// Compiling is the `--prepare` process's alone: a stand-in for the
    /// driver counts one over both programs of five cases, and three
    /// batches that each name only their own cases' programs.
    #[test]
    fn one_prepare_compiles_the_programs_every_batch_drives() {
        let case = |label: &str| Case {
            name: label.into(),
            seed: None,
            path: None,
            source: format!("component App\n  view\n    text \"{label}\" testId=\"label\"\n"),
            events: Vec::new(),
            answers: Vec::new(),
            stored: false,
            launch: Default::default(),
            prerendered: false,
        };
        let cases = ["a", "b", "a", "b", "a"].map(case);
        let (prepared, batches) = (
            std::sync::Mutex::new(Vec::new()),
            std::sync::Mutex::new(Vec::new()),
        );
        let driver = |args: &[&OsStr]| {
            let input = std::fs::read_to_string(args.last().unwrap()).unwrap();
            let input: serde_json::Value = serde_json::from_str(&input).unwrap();
            let files = |items: &serde_json::Value, key: Option<&str>| -> Vec<String> {
                let item =
                    |i: &serde_json::Value| key.map_or(i, |k| &i[k]).as_str().unwrap().into();
                items.as_array().unwrap().iter().map(item).collect()
            };
            let lines: Vec<String> = if args[0] == "--prepare" {
                let programs = files(&input["files"], None);
                prepared.lock().unwrap().push(programs.len());
                programs
                    .iter()
                    .map(|f| serde_json::json!({ "file": f, "outside": f }).to_string())
                    .collect()
            } else {
                let (programs, of_cases) = (
                    files(&input["programs"], Some("file")),
                    files(&input["cases"], Some("file")),
                );
                assert_eq!(
                    programs.iter().collect::<BTreeSet<_>>(),
                    of_cases.iter().collect::<BTreeSet<_>>()
                );
                batches.lock().unwrap().push(of_cases.len());
                of_cases
                    .iter()
                    .map(|f| serde_json::json!({ "outside": f }).to_string())
                    .collect()
            };
            Ok(Ran {
                ok: true,
                out: lines.join("\n"),
                err: String::new(),
            })
        };
        let verdicts = check_driven(
            &driver,
            Path::new("/unused"),
            &cases,
            2,
            "one-prepare",
            None,
            None,
        )
        .unwrap();
        assert_eq!(*prepared.lock().unwrap(), [2]);
        batches.lock().unwrap().sort_unstable();
        assert_eq!(*batches.lock().unwrap(), [1, 2, 2]);
        // Each case was driven with its own source's program.
        let program = |v: &JsVerdict| match v {
            JsVerdict::Outside { why, .. } => why.clone(),
            other => panic!("{other:?}"),
        };
        let of: Vec<String> = verdicts.iter().map(program).collect();
        assert_eq!([&of[2], &of[4], &of[3]], [&of[0], &of[0], &of[1]]);
        assert_ne!(of[0], of[1]);
    }

    /// The driver's key for `sin(4)` answers the runner's bits, which
    /// JavaScriptCore's `Math.sin` misses by one unit in the last place.
    #[test]
    fn a_trig_key_answers_the_runners_bits() {
        let key = format!("sin:{:016x}", 4f64.to_bits());
        assert_eq!(libm(&key).as_deref(), Some("bfe837b9dddc1eae"));
        assert_eq!(libm("tan:3fe0000000000000"), None);
        let ready = Ready {
            rust: Vec::new(),
            json: Recorded("{\"events\":[]}".into()),
            file: PathBuf::from("a"),
        };
        assert_eq!(
            ready.line(&Trig::from([(key, "bfe837b9dddc1eae".to_string())])),
            "{\"events\":[],\"file\":\"a\",\"trig\":{\"sin:4010000000000000\":\"bfe837b9dddc1eae\"}}"
        );
    }

    #[test]
    fn verdict_marks_runner_list_refusal_outside_js_and_keeps_other_divergences() {
        let js_ok = serde_json::json!({
            "lines": ["== boot", "outcome ok", "== tap \"go\"", "outcome ok"]
        })
        .to_string();
        let rust_list = vec![
            "== boot".into(),
            "outcome ok".into(),
            "== tap \"go\"".into(),
            "outcome poisoned".into(),
            "# Poisoned".into(),
            "ran task openBad poisoned".into(),
            "# Instance(Collection(\"estimated item height must be positive and finite\")) in view 5 (site 4)".into(),
        ];
        assert!(matches!(
            verdict(&rust_list, &js_ok),
            JsVerdict::Outside { js, .. } if js == ["== boot", "outcome ok"]
        ));
        let mut rust_due = rust_list[..2].to_vec();
        rust_due.push("== due".into());
        rust_due.extend_from_slice(&rust_list[5..]);
        rust_due.extend_from_slice(&rust_list[2..5]);
        assert!(matches!(
            verdict(&rust_due, &js_ok),
            JsVerdict::Outside { js, .. } if js == ["== boot", "outcome ok"]
        ));
        let js_refuses_at_boot = serde_json::json!({
            "lines": ["== boot", "outcome refused"]
        })
        .to_string();
        assert!(matches!(
            verdict(&rust_list, &js_refuses_at_boot),
            JsVerdict::Diverge { at: 1, .. }
        ));
        let js_extra_view_at_boot = serde_json::json!({
            "lines": ["== boot", "outcome ok", "view \"extra\" -", "== tap \"go\"", "outcome ok"]
        })
        .to_string();
        assert!(matches!(
            verdict(&rust_list, &js_extra_view_at_boot),
            JsVerdict::Diverge { at: 2, .. }
        ));

        let rust_opt = vec![
            "== boot".into(),
            "outcome refused".into(),
            "# Instance(Trap(RangeCount { pc: 3, non_finite: false })) in view 1 (site 0) list option scrollBehavior".into(),
        ];
        assert!(matches!(
            verdict(&rust_opt, &js_ok),
            JsVerdict::Outside { js, .. } if js.is_empty()
        ));

        let rust_other = vec![
            "== boot".into(),
            "outcome ok".into(),
            "== tap \"go\"".into(),
            "outcome refused".into(),
            "# Trap(UnwrapNone { pc: 0 })".into(),
        ];
        assert!(matches!(
            verdict(&rust_other, &js_ok),
            JsVerdict::Diverge { .. }
        ));
    }

    #[test]
    fn replay_omits_the_refusing_input_and_its_suffix() {
        let source = r#"component App
  state open = false
  state neg = -1
  action show
    open = true
  view
    column
      button "Show" testId="show" press=show
      button "Disabled" testId="disabled" disabled=true press=show
      if open
        list virtualized=true height=range(neg).length
          for x in [1, 2, 3] key=x
            text `${x}`
"#;
        let case = Case {
            name: "list refusal".into(),
            seed: None,
            path: None,
            source: source.into(),
            events: vec![
                Event::Clock(10.0),
                Event::Tap("show".into()),
                Event::InputLand,
                Event::Tap("disabled".into()),
            ],
            answers: Vec::new(),
            stored: false,
            launch: Default::default(),
            prerendered: false,
        };
        let ready = prepare(&case, Path::new("app.contract"), None, None).unwrap();
        let json: serde_json::Value = serde_json::from_str(&ready.json.0).unwrap();
        assert_eq!(
            json["events"],
            serde_json::json!([{"clock": {"$": "4024000000000000"}}])
        );
    }
}
