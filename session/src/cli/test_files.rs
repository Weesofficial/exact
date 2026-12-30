//! `exact test`: the files that a command names, each reported by itself. Files of one app
//! share its build, or its published page.
use super::*;
use crate::test_driver::{self, messages, CompileMode, SuitePlan, TestResult};
use crate::Carrying;
use contract::PortCompiled;
use contract_syntax::TestDecl;
use std::collections::{BTreeMap, BTreeSet};

const ENDING: &str = ".test.contract";
const COLLECTION: &str = "a collection belongs to an app. Test this file through the app's tests";

/// The files to run, each once. A folder stands for every test file below it, in name
/// order, and is refused if it has none.
fn named(request: &Request) -> Vec<(PathBuf, Result<(), Diagnostic>)> {
    let Some(first) = &request.target else {
        return vec![("app.test.contract".into(), Ok(()))];
    };
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for target in std::iter::once(first).chain(&request.more) {
        let mut found = Vec::new();
        let refusal = if !request.cwd.join(target).is_dir() {
            found.push(target.into());
            None
        } else if let Err(error) = below(&request.cwd, target.into(), &mut found) {
            Some(error.to_string())
        } else {
            let empty = || format!("no file in this folder ends in {ENDING}");
            found.is_empty().then(empty)
        };
        found.sort();
        for file in found {
            let path = request.cwd.join(&file);
            if seen.insert(path.canonicalize().unwrap_or(path)) {
                files.push((file, Ok(())));
            }
        }
        if let Some(why) = refusal {
            files.push((target.into(), Err(refused(Path::new(target), &why))));
        }
    }
    files
}

/// Hidden folders and installed packages hold no tests of the app.
fn below(cwd: &Path, folder: PathBuf, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(cwd.join(&folder))? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with('.') || text == "node_modules" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            below(cwd, folder.join(&name), found)?;
        } else if text.ends_with(ENDING) {
            found.push(folder.join(&name));
        }
    }
    Ok(())
}

struct TestFile {
    /// The path as the command names it.
    name: PathBuf,
    text: String,
    tests: Vec<TestDecl>,
    /// The app's folder, or this file if it declares the component under test.
    app: PathBuf,
    component: Option<String>,
    fixtures: PathBuf,
}

impl TestFile {
    // The file is read and classified before any app is looked for, so a
    // named file that is missing, does not parse or has a root that takes
    // props is refused for itself, app or none. `app.contract` stands for
    // its app. Any other file that declares a component is run standalone:
    // its first component is the root, and the session compiles the file
    // itself.
    fn read(request: &Request, name: PathBuf) -> Result<Self, Diagnostic> {
        let path = request.cwd.join(&name);
        let text = std::fs::read_to_string(&path).map_err(|e| refused(&name, &e.to_string()));
        let component = match &text {
            Ok(text) => contract::standalone_root(text).map_err(|error| match error.pass {
                "syntax" => test_driver::syntax_finding(&name, text, &error),
                _ => refused(&name, &error.to_string()),
            })?,
            Err(why) if request.target.is_some() => return Err(why.clone()),
            Err(_) => None,
        }
        .filter(|_| path.file_name() != Some("app.contract".as_ref()));
        let fixtures = path.parent().unwrap_or(&request.cwd).to_owned();
        let holds_app = |folder: &&Path| folder.join("app.contract").is_file();
        let app = match &component {
            Some(_) => path.clone(),
            None if holds_app(&fixtures.as_path()) => fixtures.clone(),
            None => app(request).or_else(|mut missing| {
                if request.target.is_none() {
                    return Err(missing);
                }
                let nearest = fixtures.ancestors().find(holds_app);
                missing.message =
                    format!("{}: no app.contract here or above the file", name.display());
                nearest.map(Path::to_owned).ok_or(missing)
            })?,
        };
        let text = text?;
        let tests = contract::app_tests(&text, &test_driver::entry(&app))
            .map_err(|why| refused(&name, &why.to_string()))?;
        if tests.is_empty() {
            return Err(refused(&name, "declare at least one test"));
        }
        let collects = |file: contract_syntax::File| !file.collections().is_empty();
        if component.is_some() && contract_syntax::parse(&text).is_ok_and(collects) {
            return Err(refused(&name, COLLECTION));
        }
        Ok(Self {
            name,
            text,
            tests,
            app,
            component,
            fixtures,
        })
    }

    fn admit(&self, mode: CompileMode, plan: Option<&exact_plan::Plan>) -> Result<(), Diagnostic> {
        if let (Some(component), Some(plan)) = (&self.component, plan) {
            test_driver::standalone(component, plan).map_err(|why| refused(&self.name, &why))?;
        }
        test_driver::check_calls(&self.tests, &self.app, mode, plan)
            .map_err(|why| refused(&self.name, &why))
    }
}

fn refused(file: &Path, why: &str) -> Diagnostic {
    explained(ids::SESSION_REFUSED, format!("{}: {why}", file.display()))
}

/// The builds of the apps under test. `None` for an app that does not compile.
struct Builds {
    builder: Option<AppBuilder>,
    /// What `--target` names. Without it the tests run as the web.
    platform: Option<&'static str>,
    /// Whether more than one session may open a build.
    shared: bool,
    apps: BTreeMap<PathBuf, Option<(Carrying, SuitePlan<'static>)>>,
}

impl Builds {
    fn of(
        &mut self,
        cwd: &Path,
        file: &TestFile,
        findings: &mut Vec<Diagnostic>,
    ) -> Result<Option<&(Carrying, SuitePlan<'static>)>, Diagnostic> {
        let mode = CompileMode::authored(self.platform);
        if let Some(built) = self.apps.get(&file.app) {
            if let Some((_, suite)) = built {
                file.admit(mode, suite.shared_plan())?;
            }
        } else {
            if let Some(platform) = self.platform {
                let entry = test_driver::entry(&file.app);
                let left_out = contract::undeclared_host(&entry, platform);
                findings.extend(left_out.map(|why| Diagnostic {
                    severity: exact_diag::Severity::Warning,
                    lost: None,
                    ..explained(ids::SESSION_REFUSED, why)
                }));
            }
            let mut admitted = Ok(());
            let built = match crate::startup::suite_source(&file.app, mode) {
                Err(error) if file.component.is_some() => {
                    return Err(refused(&file.name, &error.to_string()))
                }
                Err(error) => {
                    findings.push(compile_finding(cwd, &file.app, error));
                    None
                }
                // A component that this file uses has the collection.
                Ok(PortCompiled::Collection(_)) if file.component.is_some() => {
                    return Err(refused(&file.name, COLLECTION));
                }
                Ok(compiled) => {
                    admitted = file.admit(mode, Some(test_driver::test_plan(&compiled)));
                    let suite = SuitePlan::new(compiled, self.shared, self.builder)
                        .with_offline_images(offline_images());
                    Some((crate::built_carrier(), suite))
                }
            };
            self.apps.insert(file.app.clone(), built);
            admitted?;
        }
        Ok(self.apps[&file.app].as_ref())
    }
}

/// The path as seen from `cwd`.
fn shown<'a>(cwd: &Path, file: &'a Path) -> &'a Path {
    let within = |cwd: &Path| file.strip_prefix(cwd).ok();
    within(cwd)
        .or_else(|| within(&cwd.canonicalize().ok()?))
        .unwrap_or(file)
}

fn compile_finding(cwd: &Path, app: &Path, error: contract::CompileError) -> Diagnostic {
    let entry = crate::test_driver::entry(app);
    let file = error.file.as_deref().unwrap_or(&entry);
    let relative = shown(cwd, file);
    let fix = Fix::command("Check the app", Applicability::None, ["exact", "check"]);
    let message = format!("[{}] {}", error.id, error.message);
    let mut finding = record(ids::SESSION_REFUSED, message, fix);
    if let Ok(text) = std::fs::read_to_string(file) {
        finding.range =
            contract::edits::diagnostic_ranges(relative.display().to_string(), &text)(error.span);
    }
    finding
}

#[derive(Default)]
struct Count {
    tests: usize,
    failed: usize,
    unknown: usize,
}

impl Count {
    fn add(&mut self, other: &Self) {
        self.tests += other.tests;
        self.failed += other.failed;
        self.unknown += other.unknown;
    }

    fn summary(&self) -> String {
        let mut text = format!("{} tests, {} failed", self.tests, self.failed);
        if self.unknown > 0 {
            text.push_str(&format!(", {} unknown", self.unknown));
        }
        text
    }
}

type Ran = (TestResult, Vec<String>);

/// A test beside the text and the folder of the file that declares it.
#[derive(Clone, Copy)]
pub(super) struct Case<'a> {
    pub root: &'a Path,
    pub source: &'a str,
    pub test: &'a TestDecl,
}

/// Publish each app once for all its files, returning rows in command order.
fn hosted(
    driver: Driver,
    cwd: &Path,
    files: &[&TestFile],
    findings: &mut Vec<Diagnostic>,
) -> Vec<Vec<Ran>> {
    let mut ran: Vec<_> = files.iter().map(|_| Vec::new()).collect();
    for (first, file) in files.iter().enumerate() {
        if files[..first].iter().any(|before| before.app == file.app) {
            continue;
        }
        let members = (first..files.len()).filter(|&at| files[at].app == file.app);
        let cases = members.clone().flat_map(|at| {
            let file = files[at];
            file.tests.iter().map(|test| Case {
                root: &file.fixtures,
                source: &file.text,
                test,
            })
        });
        let cases: Vec<_> = cases.collect();
        let rows: Vec<_> = match driver {
            Driver::Web(publish) => web_test::run(publish, &file.app, &cases, findings).collect(),
            Driver::Windows(publish) => windows_test::run(publish, &file.app, &cases, findings),
            Driver::Ios(launch) => ios_test::run(launch, &file.app, &cases, findings),
        };
        let mut results = rows.into_iter();
        for at in members {
            ran[at] = results.by_ref().take(files[at].tests.len()).collect();
        }
    }
    for range in findings.iter_mut().filter_map(|f| f.range.as_mut()) {
        range.file = shown(cwd, Path::new(&range.file)).display().to_string();
    }
    ran
}

/// The platforms that `--target` names, each once.
fn platforms(request: &Request) -> Result<Vec<&'static str>, Diagnostic> {
    let named = request.strings("target");
    if let (Some(host), [_, ..]) = (request.host, named) {
        let message = format!("`exact test {host}` runs the tests on {host} itself: leave out `--target`, or leave out `{host}` to run them without a host");
        return Err(malformed_target(request, message));
    }
    let mut platforms = Vec::new();
    for name in named {
        let platform = named_platform(request, name)?;
        if !platforms.contains(&platform) {
            platforms.push(platform);
        }
    }
    Ok(platforms)
}

/// The platform that `--target` names.
pub(super) fn named_platform(request: &Request, name: &str) -> Result<&'static str, Diagnostic> {
    crate::platform(name).ok_or_else(|| {
        let names = contract::MODULE_TARGETS.join(", ");
        let message = format!("`--target` takes one of {names}, not `{name}`");
        malformed_target(request, message)
    })
}

pub(super) fn malformed_target(request: &Request, message: String) -> Diagnostic {
    let fix = Fix::command(
        format!("See what `{}` takes", request.verb),
        Applicability::MachineApplicable,
        ["exact", "help", request.verb],
    );
    record(ids::CLI_ARGUMENT_MALFORMED, message, fix)
}

/// Runs the files once, or once for each platform that `--target` names.
pub(super) fn run_tests(
    request: &Request,
    build: Option<AppBuilder>,
    driver: Option<Driver>,
) -> Outcome {
    let platforms = match platforms(request) {
        Ok(platforms) => platforms,
        Err(refusal) => return Outcome::refused(vec![refusal]),
    };
    if platforms.is_empty() {
        let (rows, text, findings) = run_on(request, build, driver, None);
        return outcome(rows, text, findings);
    }
    let (mut rows, mut lines, mut findings) = (Vec::new(), Vec::new(), Vec::new());
    let several = platforms.len() > 1;
    for platform in platforms {
        let (mut ran, text, found) = run_on(request, build, driver, Some(platform));
        for row in &mut ran {
            row["platform"] = json!(platform);
        }
        rows.append(&mut ran);
        lines.extend(text.lines().map(|line| format!("{platform}: {line}")));
        findings.extend(found.into_iter().map(|mut finding| {
            finding.message = format!("{platform}: {}", finding.message);
            finding
        }));
    }
    if several {
        lose_only_its_tests(&rows, &mut findings);
    }
    outcome(rows, lines.join("\n"), findings)
}

fn outcome(rows: Vec<Value>, text: String, findings: Vec<Diagnostic>) -> Outcome {
    if rows.is_empty() {
        return Outcome::refused(findings);
    }
    let mut result = Outcome::new(json!({ "tests": rows }), text);
    result.findings = findings;
    result
}

fn run_on(
    request: &Request,
    build: Option<AppBuilder>,
    driver: Option<Driver>,
    platform: Option<&'static str>,
) -> (Vec<Value>, String, Vec<Diagnostic>) {
    let read = |(name, listed): (PathBuf, Result<(), Diagnostic>)| {
        let file = listed.and_then(|()| TestFile::read(request, name.clone()));
        (name, file)
    };
    let files: Vec<_> = named(request).into_iter().map(read).collect();
    let read: Vec<_> = files.iter().filter_map(|(_, f)| f.as_ref().ok()).collect();
    let mut findings = Vec::new();
    let mut hosted =
        driver.map(|driver| hosted(driver, &request.cwd, &read, &mut findings).into_iter());
    let mut tests = read.iter().flat_map(|file| &file.tests);
    let mut builds = Builds {
        builder: build,
        platform,
        shared: tests.clone().count() > 1 || tests.any(test_driver::reloads),
        apps: BTreeMap::new(),
    };
    let mut rows = Vec::new();
    let mut all = Count::default();
    let mut told = BTreeSet::new();
    let mut lines = Vec::new();
    for (name, file) in files {
        let ran = file.and_then(|file| {
            let ran = hosted.as_mut().and_then(Iterator::next);
            let needs_host = |test| test_driver::host_requirement_at(test).is_some();
            let build = match ran.is_some() || file.tests.iter().all(needs_host) {
                true => None,
                false => builds.of(&request.cwd, &file, &mut findings)?,
            };
            Ok(report(
                &file,
                platform,
                build,
                ran,
                &mut told,
                &mut rows,
                &mut findings,
            ))
        });
        let count = ran.map_err(|refusal| findings.push(refusal)).ok();
        count.iter().for_each(|count| all.add(count));
        lines.push((name, count));
    }
    if lines.len() > 1 {
        lose_only_its_tests(&rows, &mut findings);
    }
    (rows, summary(&lines, &all), findings)
}

/// A refusal says that nothing ran, but another file or platform did.
fn lose_only_its_tests(rows: &[Value], findings: &mut [Diagnostic]) {
    if rows.iter().all(|row| row.get("unknown").is_some()) {
        return;
    }
    let nothing = |finding: &&mut Diagnostic| finding.lost.as_deref() == Some("Nothing ran.");
    for finding in findings.iter_mut().filter(nothing) {
        finding.lost = Some("Its tests did not run.".into());
    }
}

/// The sum, after one line for each file when there are several.
fn summary(lines: &[(PathBuf, Option<Count>)], all: &Count) -> String {
    let said = |count: &Option<Count>| {
        let count = count.as_ref().map(Count::summary);
        count.unwrap_or_else(|| "did not run".into())
    };
    if let [(_, count)] = lines {
        return said(count);
    }
    let mut text = String::new();
    for (name, count) in lines {
        text.push_str(&format!("{}: {}\n", name.display(), said(count)));
    }
    text.push_str(&all.summary());
    match lines.iter().filter(|(_, count)| count.is_none()).count() {
        0 => {}
        unread => text.push_str(&format!(", {unread} of {} files did not run", lines.len())),
    }
    text
}

/// The inputs in order. A `clock` step can fire one timer thousands of times in a row.
fn trace(inputs: &[String]) -> String {
    let runs = inputs.chunk_by(|a, b| a == b);
    let said = runs.map(|run| match run.len() {
        1 => run[0].clone(),
        times => format!("{} ({times} times)", run[0]),
    });
    said.collect::<Vec<_>>().join("; ")
}

fn report(
    file: &TestFile,
    platform: Option<&'static str>,
    hostless: Option<&(Carrying, SuitePlan<'static>)>,
    hosted: Option<Vec<Ran>>,
    told: &mut BTreeSet<(PathBuf, String)>,
    rows: &mut Vec<Value>,
    findings: &mut Vec<Diagnostic>,
) -> Count {
    let name = file.name.display().to_string();
    let mut range = contract::edits::diagnostic_ranges(name.clone(), &file.text);
    let mut count = Count::default();
    let mut unusable = BTreeSet::new();
    let mut hosted = hosted.map(Vec::into_iter);
    for test in &file.tests {
        let explain = |id, why: &str| explained(id, format!("{}: {why}", test.name));
        let mut inputs = Vec::new();
        let (mut result, mut said) = (TestResult::default(), vec![]);
        let mut repeated = None;
        if let Some(rows) = &mut hosted {
            (result, inputs) = rows.next().expect("one host result per test");
            if let Some((span, why)) = &mut result.unknown {
                *why = format!("{name}:{span}: {why}");
            }
        } else if let Some(reason) = test_driver::host_requirement_at(test) {
            result.unknown = Some(reason);
        } else if let Some((carrying, suite)) = hostless {
            let cases = test_driver::TestApp {
                path: &file.app,
                fixtures: &file.fixtures,
                carrying,
                suite: Some(suite),
                platform,
            };
            match cases.authored(test) {
                Ok(ran) => (result, said) = ran,
                Err(failure) => {
                    // An app that cannot start fails every test for the same list of reasons.
                    if let Some((first, _)) = failure.1.split_once('\n') {
                        let again = !told.insert((file.app.clone(), failure.1.clone()));
                        repeated = again.then(|| format!("{first}\nThe rest is the same as in the first test that says this."));
                    }
                    result.failures.push(failure);
                }
            }
        }
        let mut asides: Vec<_> = said.iter().map(|said| (None, said.clone())).collect();
        // No step fails when the app cannot use a reply, so say it beside the test.
        for (at, cause) in result.watch.unusable {
            if unusable.insert((at.map(|at| (at.line, at.col)), cause.clone())) {
                asides.push((at, format!("the app could not use a reply: {cause}")));
            }
        }
        inputs.extend(result.turns.into_iter().map(|turn| turn.input.to_string()));
        let hits: Vec<_> = result
            .hits
            .into_iter()
            .map(|hit| json!({"ticket": hit.work.capability.ticket, "reply": hit.reply}))
            .collect();
        result.failures.append(&mut result.assertions);
        // What the session's end said that fails nothing: beside the test's row, and a
        // warning.
        for (at, sentence) in &asides {
            let mut finding = explain(ids::SESSION_REFUSED, sentence);
            finding.severity = exact_diag::Severity::Warning;
            finding.range = at.and_then(&mut range);
            findings.push(finding);
        }
        // A launch preference can fail at the initial checkpoint, before any input.
        let mut traced = false;
        let mut add = |mut finding: Diagnostic, loss: &str| {
            if !inputs.is_empty() {
                finding = finding.lost(loss);
                if !traced {
                    let mut actual = trace(&inputs);
                    if let Some(checkpoint) = &result.checkpoint {
                        actual.push_str(&format!(" -> checkpoint {checkpoint}"));
                    }
                    finding = finding.actual(actual);
                    traced = true;
                }
            }
            findings.push(finding);
        };
        for (span, why) in &result.failures {
            let mut finding = explain(ids::VERIFY_FALSE, repeated.as_ref().unwrap_or(why));
            finding.range = range(*span);
            add(finding, "The test failed.");
        }
        let failures = messages(result.failures);
        let mut row = json!({
            "file": name, "name": test.name, "failures": failures, "injected": hits,
            "carrier_asks": result.carrier_asks, "inputs": inputs, "checkpoint": result.checkpoint,
        });
        if !result.held_sends.is_empty() {
            row["held_sends"] = json!(result.held_sends);
        }
        if let Some((span, reason)) = result.unknown {
            count.unknown += 1;
            let mut finding = explain(ids::VERIFY_INCOMPLETE, &reason);
            finding.range = range(span);
            add(finding, "The test did not finish.");
            row["unknown"] = json!(reason);
        } else if hosted.is_none() && hostless.is_none() {
            count.unknown += 1;
            row["unknown"] = json!("The app did not compile.");
        } else if !failures.is_empty() {
            count.failed += 1;
        }
        if !said.is_empty() {
            row["closed"] = json!(said);
        }
        rows.push(row);
    }
    count.tests = file.tests.len();
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "component App\n  view\n    text \"Hello\" testId=\"title\"\n";
    const GOOD: &str = "test \"greets\"\n  expect text \"title\" == \"Hello\"\n";
    const TWO: &str = "test \"greets\"\n  expect text \"title\" == \"Hello\"\n\
        test \"parts\"\n  expect text \"title\" == \"Bye\"\n";

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn request(cwd: &Path, targets: &[&str]) -> Request {
        let mut targets = targets.iter().map(|target| target.to_string());
        Request {
            verb: "test",
            host: None,
            target: targets.next(),
            more: targets.collect(),
            flags: Default::default(),
            args: [("target", None)].into(),
            argv: vec![],
            cwd: cwd.into(),
        }
    }

    /// The file and line of each finding.
    fn places(outcome: &Outcome) -> Vec<(&str, usize)> {
        let ranges = outcome.findings.iter().map(|f| f.range.as_ref().unwrap());
        ranges.map(|r| (r.file.as_str(), r.line)).collect()
    }

    #[test]
    fn windows_rejects_an_unsupported_step_before_publishing_the_app() {
        let suite = r#"test "tree"
  tap "meter"
  expect tree has "meter"
"#;
        let dir = folder(&[("app.contract", APP), ("app.test.contract", suite)]);
        let mut command = request(dir.path(), &[]);
        command.host = Some("windows");
        let result = windows_test(&command, |_, _| panic!("published an unsupported case"));
        assert_eq!(places(&result), [("app.test.contract", 3)]);
        assert!(result.result["tests"][0]["unknown"].is_string());
    }

    #[test]
    fn live_failures_show_the_inputs_once_without_a_checkpoint() {
        let dir = folder(&[("app.contract", APP), ("app.test.contract", GOOD)]);
        let request = request(dir.path(), &[]);
        let file = TestFile::read(&request, "app.test.contract".into()).unwrap();
        let mut result = TestResult::default();
        let at = file.tests[0].span;
        result.failures.push((at, "title differs".into()));
        result.unknown = Some((at, "lost the host".into()));
        let mut findings = Vec::new();
        let inputs = vec!["open /".into(), "drag list 0 -80 over 300".into()];
        report(
            &file,
            None,
            None,
            Some(vec![(result, inputs)]),
            &mut BTreeSet::new(),
            &mut Vec::new(),
            &mut findings,
        );
        assert_eq!(findings[0].lost.as_deref(), Some("The test failed."));
        assert_eq!(
            findings[0].actual.as_deref(),
            Some("open /; drag list 0 -80 over 300")
        );
        assert!(findings[1].actual.is_none());
    }

    #[test]
    fn a_folder_reports_each_of_its_test_files() {
        let dir = folder(&[
            ("app.contract", APP),
            ("tests/b.test.contract", GOOD),
            ("tests/a.test.contract", TWO),
            (
                "tests/deep/c.test.contract",
                "test \"broken\"\n  expect text ==\n",
            ),
            ("tests/notes.txt", "no test"),
            ("tests/.kept/x.test.contract", GOOD),
            ("tests/node_modules/x.test.contract", GOOD),
        ]);
        let named = ["tests/b.test.contract", "./tests/b.test.contract", "tests"];
        let out = run_tests(&request(dir.path(), &named), None, None);
        assert_eq!(
            out.text,
            "tests/b.test.contract: 1 tests, 0 failed\n\
             tests/a.test.contract: 2 tests, 1 failed\n\
             tests/deep/c.test.contract: did not run\n\
             3 tests, 1 failed, 1 of 3 files did not run",
            "{:?}",
            out.findings
        );
        assert_eq!(
            places(&out),
            [
                ("tests/a.test.contract", 4),
                ("tests/deep/c.test.contract", 2)
            ]
        );
        let rows = out.result["tests"].as_array().unwrap();
        let rows: Vec<_> = rows
            .iter()
            .map(|row| (&row["file"], &row["name"]))
            .collect();
        assert_eq!(
            json!(rows),
            json!([
                ["tests/b.test.contract", "greets"],
                ["tests/a.test.contract", "greets"],
                ["tests/a.test.contract", "parts"],
            ])
        );
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        let empty = run_tests(&request(dir.path(), &["empty", "tests/.kept"]), None, None);
        assert!(empty
            .text
            .starts_with("empty: did not run\ntests/.kept/x.test.contract: 1 tests, 0 failed\n"));
        assert!(empty.findings[0].message.contains("empty: no file"));
    }

    #[test]
    fn the_files_of_one_app_share_its_build() {
        let dir = folder(&[
            ("app.contract", APP),
            ("a.test.contract", GOOD),
            ("tests/b.test.contract", TWO),
        ]);
        let mut builds = Builds {
            builder: None,
            platform: None,
            shared: true,
            apps: BTreeMap::new(),
        };
        let request = request(dir.path(), &[]);
        let built = ["a.test.contract", "tests/b.test.contract"].map(|name| {
            let file = TestFile::read(&request, name.into()).unwrap();
            let build = builds.of(dir.path(), &file, &mut vec![]).unwrap().unwrap();
            std::ptr::from_ref(build)
        });
        assert!(std::ptr::eq(built[0], built[1]));
    }

    #[test]
    fn an_app_that_does_not_compile_is_reported_once() {
        let dir = folder(&[
            ("app.contract", "component App\n  view\n    text missing\n"),
            ("a.test.contract", GOOD),
            ("b.test.contract", GOOD),
            ("Card.contract", &format!("{APP}{GOOD}")),
        ]);
        let named = ["a.test.contract", "Card.contract", "b.test.contract"];
        let out = run_tests(&request(dir.path(), &named), None, None);
        assert_eq!(places(&out), [("app.contract", 3)], "{:?}", out.findings);
        assert!(
            out.text.ends_with("3 tests, 0 failed, 2 unknown"),
            "{}",
            out.text
        );
        assert!(out.text.contains("Card.contract: 1 tests, 0 failed\n"));
    }

    /// Every test of an app that cannot start fails for one list of reasons.
    #[test]
    fn the_files_of_an_app_that_cannot_start_print_its_reasons_once() {
        let build = AppBuilder {
            typescript: |_| Err("first reason\nsecond reason".into()),
            rust: |_, _| Ok(None),
            web: |_, _, _| false,
        };
        let app = "component App\n  resource said = words() as shape string\n  view\n    text said testId=\"title\"\n";
        let dir = folder(&[
            ("app.contract", app),
            // An import makes the app need the build.
            (
                "app.ts",
                "import { said } from \"./said\"\nexport function words() { return said }\n",
            ),
            ("said.ts", "export const said = \"\"\n"),
            ("app.json", r#"{"app":{"id":"test.said","name":"Said"}}"#),
            ("a.test.contract", TWO),
            ("b.test.contract", GOOD),
        ]);
        let named = ["a.test.contract", "b.test.contract"];
        let out = run_tests(&request(dir.path(), &named), Some(build), None);
        let whole = |text: &str| text.contains("second reason");
        let told: Vec<_> = out.findings.iter().map(|f| whole(&f.message)).collect();
        assert_eq!(told, [true, false, false], "{:?}", out.findings);
        for row in out.result["tests"].as_array().unwrap() {
            assert!(whole(&row["failures"].to_string()), "{row}");
        }
    }
}
