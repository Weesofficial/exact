//! The route-history product run against the emitted publication, hostless, through the one comparison.
use super::{generate, routes};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};

/// Word `index` of exactly `length` operations over the alphabet, least significant first.
pub fn word(alphabet: &[Value], length: usize, mut index: usize) -> Vec<Value> {
    (0..length)
        .map(|_| {
            let op = alphabet[index % alphabet.len()].clone();
            index /= alphabet.len();
            op
        })
        .collect()
}
/// Each length-n word also exercises the checkpoints of all its prefixes.
pub fn words(a: &[Value], n: u32) -> impl ExactSizeIterator<Item = Vec<Value>> + '_ {
    (0..a.len().pow(n)).map(move |i| word(a, n as usize, i))
}
/// The blocking selection: every word through length two, and `sampled` length-four words
/// drawn by a fixed linear congruential sequence from `seed`.
pub fn blocking(seed: u64, sampled: usize) -> Vec<Vec<Value>> {
    let a = generate::alphabet();
    let mut out: Vec<_> = words(&a, 2).collect();
    out.extend(seeded(seed, sampled));
    out
}
/// `n` length-four words drawn by a fixed linear congruential sequence from `seed`.
pub fn seeded(seed: u64, n: usize) -> Vec<Vec<Value>> {
    let a = generate::alphabet();
    let mut state = seed;
    (0..n)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            word(&a, 4, (state >> 33) as usize % a.len().pow(4))
        })
        .collect()
}
pub fn page(steps: &[Value], plan: &exact_plan::Plan, title: &str) -> Value {
    routes::trace_plan(
        &generate::case("history", generate::FIXTURE, "/items/a", json!(steps), &[]),
        plan.clone(),
        title.into(),
    )
}
/// The history as the carriers print it: the entry, then each step.
pub fn history(entry: &str, steps: &[Value]) -> String {
    std::iter::once(entry.to_owned())
        .chain(steps.iter().map(|s| {
            ["op", "url", "ticket", "id", "value", "by"]
                .iter()
                .map(|key| &s[key])
                .filter(|v| !v.is_null())
                .map(|v| v.as_str().map_or(v.to_string(), str::to_owned))
                .collect::<Vec<_>>()
                .join(" ")
        }))
        .collect::<Vec<_>>()
        .join(" · ")
}
#[derive(Default)]
pub struct Run {
    pub runs: usize,
    pub failed: usize,
    pub frames: usize,
    pub ms: f64,
    pub failures: Vec<(String, String)>,
    pub stacks: BTreeSet<String>,
    pub missing_pushes: BTreeMap<String, String>,
    pub missing_push_runs: usize,
}
impl Run {
    pub fn summary(out: &Value, runs: usize) -> Self {
        let mut run = Self {
            runs,
            frames: out["frames"].as_u64().unwrap() as usize,
            ms: out["ms"].as_f64().unwrap(),
            ..Self::default()
        };
        for failure in out["failures"].as_array().unwrap() {
            let history = failure["history"].as_str().unwrap();
            let reason = failure["reason"].as_str().unwrap();
            run.failures.push((history.into(), reason.into()));
            if failure["stack"] == true {
                run.stacks.insert(history.into());
            }
        }
        run
    }
    pub fn include(&mut self, segment: Self) {
        self.ms = self.ms.max(segment.ms);
        self.runs += segment.runs;
        self.failed += segment.failed;
        self.frames += segment.frames;
        self.failures.extend(segment.failures);
        self.stacks.extend(segment.stacks);
        self.missing_pushes.extend(segment.missing_pushes);
        self.missing_push_runs += segment.missing_push_runs;
    }

    pub fn report(&self, product: &str, elapsed: std::time::Duration) -> String {
        let mut ordered: Vec<_> = self.failures.iter().collect();
        ordered.sort_by_key(|(h, _)| (h.matches(" · ").count(), h.len(), h));
        let mut groups = ["visit,visits", "stack", "value", "other"].map(|name| (name, vec![]));
        for (h, reason) in ordered {
            let stack = self.stacks.contains(h);
            let mut differs = [false, stack, false, false];
            for field in reason.split_once(": ").unwrap().1.split(',') {
                match field {
                    "visit" | "visits" => differs[0] = !stack,
                    "value" => differs[2] = true,
                    _ => differs[3] = true,
                }
            }
            for (group, touched) in groups.iter_mut().zip(differs) {
                if touched {
                    group.1.push((h, reason));
                }
            }
        }
        let mut report = format!(
            "{product}: {} segments, {} failed, {} checkpoints in agreeing segments, {} distinct failing prefixes, {:.2}s wall",
            self.runs, self.failed, self.frames, self.failures.len(), elapsed.as_secs_f64()
        );
        for (name, rows) in groups {
            report += &format!("\n  {name} = {}", rows.len());
            for (history, reason) in rows.iter().take(3) {
                report += &format!("\n    {history} ({reason})");
            }
        }
        if self.missing_push_runs != 0 {
            let mut addresses = BTreeMap::new();
            for url in self.missing_pushes.values() {
                *addresses.entry(url).or_insert(0) += 1;
            }
            report += &format!(
                "\n  redo without a usable push in {} segments: {:?}",
                self.missing_push_runs, addresses
            );
        }
        report
    }

    pub fn redo_ledger(
        &self,
        rows: &[Value],
        subject: &str,
        ran: impl Fn(&str) -> bool,
    ) -> (BTreeSet<&str>, Vec<String>) {
        let mut listed = BTreeMap::new();
        for row in rows.iter().filter(|row| row["subject"] == subject) {
            let text = |k: &str| row[k].as_str().unwrap();
            let check = (text("address"), text("fields"), row["stack"] == true);
            assert!(listed.insert(text("check"), check).is_none());
        }
        let mut accepted = BTreeSet::new();
        for (h, fields) in &self.failures {
            if let Some(url) = self.missing_pushes.get(h) {
                let actual = (url.as_str(), fields.as_str(), self.stacks.contains(h));
                if listed.get(h.as_str()) == Some(&actual) {
                    accepted.insert(h.as_str());
                }
            }
        }
        let errors = self
            .missing_pushes
            .iter()
            .filter(|(h, _)| !accepted.contains(h.as_str()))
            .map(|(h, url)| format!("{h}: redo to {url} has no matching ledger disagreement"))
            .chain(
                listed
                    .keys()
                    .filter(|&&h| ran(h) && !accepted.contains(h))
                    .map(|h| format!("{h}: listed redo disagreement changed or passed")),
            )
            .collect();
        (accepted, errors)
    }
}

#[test]
fn history_report_counts_each_kind_across_segments() {
    let mut run = Run::default();
    for (history, fields, stack) in [
        ("/x · back · forward · reload", "value", false),
        ("/y · back · forward", "visit,visits", true),
        ("/y · back", "visit,visits", false),
        ("/y · reload", "value", false),
        ("/z · reload", "count,value", false),
        ("/x · back · reload", "value", false),
    ] {
        run.include(Run {
            runs: 1,
            failed: 1,
            failures: vec![(history.into(), format!("checkpoint 1: {fields}"))],
            stacks: stack.then(|| history.to_owned()).into_iter().collect(),
            ..Default::default()
        });
    }
    let report = run.report("history", std::time::Duration::ZERO);
    assert!(report.contains("6 segments, 6 failed"));
    for tally in ["visit,visits = 1", "stack = 1", "value = 4", "other = 1"] {
        assert!(report.contains(tally), "{report}");
    }
    assert!(report.contains("/x · back · reload"));
    assert!(!report.contains("/x · back · forward · reload"));
}

#[test]
fn redo_ledger_requires_the_address_and_stack_failure() {
    let h = "/x · back · forward";
    let fields = "checkpoint 2: visit,visits";
    let rows = [json!({"subject":"routes-history","check":h,"address":"/",
        "fields":fields,"stack":true})];
    let run = Run {
        failures: vec![(h.into(), fields.into())],
        stacks: BTreeSet::from([h.into()]),
        missing_pushes: BTreeMap::from([(h.into(), "/".into())]),
        ..Default::default()
    };
    let judge = |run: &Run| {
        let (accepted, errors) = run.redo_ledger(&rows, "routes-history", |_| true);
        (accepted.len(), errors.len())
    };
    assert_eq!(judge(&run), (1, 0));
    let mut changed = run;
    changed.stacks.clear();
    assert_eq!(judge(&changed), (0, 2));
    changed.missing_pushes.clear();
    assert_eq!(judge(&changed), (0, 1));
}
/// Trace each word with the runner and compare it in `workers` hostless carriers.
pub fn run_at(words: &[Vec<Value>], workers: usize, subject: &str, entry: &str) -> Run {
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    super::publish(subject, &site, true);
    let (plan, title) = routes::subject(subject);
    let mut run = Run::default();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                let (plan, title, site) = (&plan, &title, &site);
                scope.spawn(move || {
                    let mut child = Command::new("bun")
                        .arg("web/tests/routes-hostless.mjs")
                        .arg("--product")
                        .arg(site)
                        .current_dir(generate::root())
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .spawn()
                        .unwrap();
                    let mut stdin = std::io::BufWriter::new(child.stdin.take().unwrap());
                    for steps in words.iter().skip(worker).step_by(workers) {
                        let case = generate::case("history", subject, entry, json!(steps), &[]);
                        let page = routes::trace_plan(&case, plan.clone(), title.clone());
                        serde_json::to_writer(&mut stdin, &page).unwrap();
                        stdin.write_all(b"\n").unwrap();
                    }
                    drop(stdin);
                    let out = child.wait_with_output().unwrap();
                    assert!(out.status.success(), "hostless product carrier failed");
                    let line = out
                        .stdout
                        .lines()
                        .map(Result::unwrap)
                        .find_map(|l| l.strip_prefix("ROUTES_PRODUCT=").map(str::to_owned))
                        .expect("product summary");
                    serde_json::from_str::<Value>(&line).unwrap()
                })
            })
            .collect();
        for handle in handles {
            let mut out = handle.join().unwrap();
            let count = |k: &str| out[k].as_u64().unwrap() as usize;
            let mut part = Run::summary(&out, count("runs"));
            part.failed = count("failed");
            part.missing_push_runs = count("missingPushRuns");
            let missing: Vec<(String, String)> =
                serde_json::from_value(out["missingPushes"].take()).unwrap();
            part.missing_pushes.extend(missing);
            run.include(part);
        }
    });
    assert_eq!(run.runs, words.len(), "the carrier must run each history");
    run.failures.sort();
    run.failures.dedup();
    run
}
/// Compare the product's disagreements with the list's `history` rows. A disagreement is listed by its
/// shortest history; a longer history from the same entry that ends in the same steps, with the same
/// differing fields, is the same disagreement. A listed history that ran and agreed is a failure.
pub fn judge(r: &Run, words: &[Vec<Value>], rows: &[Value]) -> Vec<String> {
    let ran: BTreeSet<String> = words
        .iter()
        .flat_map(|w| (0..=w.len()).map(|n| history("/items/a", &w[..n])))
        .collect();
    let (redo, mut out) = r.redo_ledger(rows, "routes-history", |h| ran.contains(h));
    let rows: Vec<(String, String)> = rows
        .iter()
        .filter(|w| w["subject"] == "history")
        .map(|w| {
            (
                w["check"].as_str().unwrap().to_owned(),
                w["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    fn fields(reason: &str) -> &str {
        reason.split_once(": ").map_or(reason, |(_, f)| f)
    }
    fn parts(history: &str) -> (&str, &str) {
        history.split_at(history.find(" · ").unwrap_or(history.len()))
    }
    let covers = |(h0, r0): &(String, String), (h, r): &(String, String)| {
        let (entry, suffix) = parts(h0);
        let (start, steps) = parts(h);
        fields(r0) == fields(r) && entry == start && steps.ends_with(suffix)
    };
    out.extend(
        r.failures
            .iter()
            .filter(|f| !redo.contains(f.0.as_str()) && !rows.iter().any(|w| covers(w, f)))
            .map(|(h, reason)| format!("{h}: {reason}: unlisted disagreement")),
    );
    for (h0, r0) in &rows {
        let earlier = r
            .failures
            .iter()
            .any(|(h, _)| h0.starts_with(&format!("{h} · ")));
        if ran.contains(h0) && !earlier && !r.failures.iter().any(|f| f.0 == *h0 && f.1 == *r0) {
            out.push(format!(
                "{h0}: listed as `{r0}` but ran {}",
                r.failures
                    .iter()
                    .find(|f| f.0 == *h0)
                    .map_or("in agreement".to_owned(), |f| format!("as `{}`", f.1))
            ));
        }
    }
    out
}
