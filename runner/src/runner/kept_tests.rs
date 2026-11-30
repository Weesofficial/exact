//! Persisted-answer identity and request context (LLP 1027.005 D3–D6).
use super::*;

#[path = "kept_identity_tests.rs"]
mod identity;
#[path = "kept_presence_tests.rs"]
mod presence;
#[path = "kept_private_tests.rs"]
mod private;
#[path = "kept_secrets_tests.rs"]
mod secrets;
#[path = "kept_time_tests.rs"]
mod time;
use crate::{Answer, Outcome, Request, Store};
use exact_kernel::{Kernel, NodeType};
use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode, Plan, TypeKind, Value};

struct Source {
    ready: bool,
    later: bool,
    same_request: bool,
    fail: bool,
    value: Value,
    asks: Vec<Vec<Value>>,
    parses: Vec<Vec<Value>>,
    /// A device line whose app keeps no answers: Health's (LLP 1069.008.000
    /// D7), the contacts' or a calendar's (LLP 1133.018 D8).
    private: Option<&'static str>,
    /// Each ask calls native code: `native.call` when it answers now, a
    /// request to `exact-native:` when later.
    native: bool,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            ready: false,
            later: false,
            same_request: false,
            fail: false,
            value: Value::str("fresh"),
            asks: Vec::new(),
            parses: Vec::new(),
            private: None,
            native: false,
        }
    }
}

impl DataSource for Source {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        unreachable!("the fixture implements answer")
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if source == "guard" {
            return Ok(Answer::Now(Value::Number(1.)));
        }
        assert!(
            self.ready,
            "a deferred source must not run before readiness"
        );
        store.get("token");
        self.asks.push(args.to_vec());
        if self.native && !self.later {
            store.observe_native_call();
        }
        Ok(if self.native && self.later {
            Answer::Later(Request::native(b"{}".to_vec()))
        } else if self.later {
            let suffix = if self.same_request {
                "same"
            } else {
                args[args.len() - 2].text()
            };
            Answer::Later(Request::get(&format!("https://example.test/{suffix}")))
        } else {
            Answer::Now(self.value.clone())
        })
    }

    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        args: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        self.parses.push(args.to_vec());
        if self.fail {
            return Err(DataError::Unavailable("failed activation".into()));
        }
        Ok(Answer::Now(self.value.clone()))
    }

    fn ready(&self) -> bool {
        self.ready
    }

    fn grants(&self) -> &str {
        match self.private {
            Some("health-read") => "secret.keep token\nnet.fetch https://example.test\ndevice.health-read purpose.p",
            Some("contacts") => "secret.keep token\nnet.fetch https://example.test\ndevice.contacts purpose.p",
            Some("calendar") => "secret.keep token\nnet.fetch https://example.test\ndevice.calendar purpose.p",
            Some(_) => "secret.keep token\nnet.fetch https://example.test\ndevice.calendar-write-only purpose.p",
            None => "secret.keep token\nnet.fetch https://example.test",
        }
    }
}

fn full(car: &str, minute: &str, revision: f64) -> Vec<Value> {
    vec![Value::str(car), Value::str(minute), Value::Number(revision)]
}

fn plan(context: u16, empty_call: bool) -> Plan {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let string = b.primitive(TypeKind::String);
    let number = b.primitive(TypeKind::Number);
    let optional = b.option(number);
    let a = b.constant(&Value::str("A"));
    let car = b.slot("car", string, a);
    let initial_minute = b.constant(&Value::str("100"));
    let minute = b.slot("minute", string, initial_minute);
    let zero = b.constant(&Value::Number(0.));
    let revision = b.slot("revision", number, zero);
    let tick = b.slot("tick", number, zero);
    let one = b.constant(&Value::some(Value::Number(1.)));
    let guard = b.slot("guard", optional, one);
    let args: Vec<_> = [car, minute, revision]
        .into_iter()
        .skip(usize::from(empty_call))
        .map(|slot| {
            let mut a = Asm::new();
            a.load_slot(slot);
            b.code(a)
        })
        .collect();
    let answer = b.resource(
        "answer",
        "answer",
        &args,
        string,
        Some(&Value::str("loading")),
    );
    b.set_resource_context(answer, context);
    b.set_resource_reader(answer, true);
    let initial = full("A", "100", 0.);
    b.set_resource_initial_args(answer, &initial[usize::from(empty_call)..]);
    for (name, slot, ty) in [
        ("car", car, string),
        ("minute", minute, string),
        ("revision", revision, number),
        ("tick", tick, number),
    ] {
        let mut body = Asm::new();
        body.load_param(0).store_slot(slot);
        let body = b.code(body);
        b.action(name, &[("value", ty)], &[slot], body);
    }
    let mut body = Asm::new();
    body.refresh(answer);
    let body = b.code(body);
    b.action("refresh", &[], &[], body);
    let mut body = Asm::new();
    body.load_param(0).store_slot(car);
    body.simple(Opcode::None).store_slot(guard);
    let body = b.code(body);
    b.action("refuse", &[("car", string)], &[car, guard], body);
    // The answer's tentative state is visited before this argument refuses.
    let mut arg = Asm::new();
    arg.load_slot(guard).simple(Opcode::Unwrap);
    let arg = b.code(arg);
    let guard = b.resource("guard", "guard", &[arg], number, Some(&Value::Number(1.)));
    b.set_resource_initial_args(guard, &[Value::Number(1.)]);
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    b.finish().unwrap()
}

fn entry(args: &[Value], value: &Value) -> Vec<(String, Vec<u8>)> {
    vec![(kept::kept_name("answer"), kept::encode(args, value))]
}

fn boot(plan: Plan, source: Source, snapshot: Vec<(String, Vec<u8>)>) -> Runner<Source> {
    Runner::boot_stored(
        plan,
        source,
        Kernel::with_monospace(),
        snapshot,
        Default::default(),
        "/",
    )
    .unwrap()
}

fn seeded() -> Runner<Source> {
    boot(
        plan(2, false),
        Source::default(),
        entry(&[Value::str("A")], &Value::str("kept")),
    )
}

fn shows(r: &Runner<Source>, value: &str) {
    assert_eq!(r.resource("answer"), Some(&Value::str(value)));
}

fn state(r: &Runner<Source>) -> &ResourceState {
    r.resources[0].state.as_ref().unwrap()
}

fn answer_writes(r: &Runner<Source>) -> usize {
    r.store
        .writes()
        .iter()
        .filter(|write| write.name == kept::kept_name("answer"))
        .count()
}

fn provisional(r: &Runner<Source>) {
    assert!(r.carry().resources.iter().all(|(n, ..)| n != "answer"));
    let checkpoint = r.document_checkpoint("/");
    assert!(checkpoint.answers.iter().all(|(n, ..)| n != "answer"));
    assert!(checkpoint.pending.iter().any(|name| name == "answer"));
    assert_eq!(answer_writes(r), 0);
}

#[test]
fn seed_survives_two_context_changes_and_activation_asks_the_latest_full_arguments() {
    let mut r = seeded();
    r.measure(true, false);
    let observed: serde_json::Value = serde_json::from_str(&crate::agent::state(&r)).unwrap();
    assert_eq!(
        observed["resourceStatus"]["answer"]["displayed"],
        "retained"
    );
    assert_eq!(observed["resourceStatus"]["answer"]["keptSeed"], true);
    assert_eq!(
        observed["resourceStatus"]["answer"]["displayedGeneration"],
        serde_json::Value::Null
    );
    assert_eq!(
        observed["resourceStatus"]["answer"]["argumentsEqual"],
        serde_json::Value::Null
    );
    shows(&r, "kept");
    assert!(state(&r).kept_seed);
    provisional(&r);
    r.act("minute", vec![Value::str("200")]).unwrap();
    r.act("revision", vec![Value::Number(2.)]).unwrap();
    shows(&r, "kept");
    assert_eq!(state(&r).args, [Value::str("A")]);
    assert!(state(&r).kept_seed);
    assert!(r.data.asks.is_empty());
    provisional(&r);
    r.data.ready = true;
    assert!(r.data_ready().unwrap().is_some());
    assert_eq!(r.data.asks, [full("A", "200", 2.)]);
    shows(&r, "fresh");
    assert!(!state(&r).kept_seed);
    assert!(!r.resources[0].stale);
    assert!(
        r.journal()
            .any(|l| l.contains("answer answered differently from its kept answer")),
        "a contradicted kept answer is journaled (LLP 1102 §3.17)"
    );
    assert_eq!(state(&r).args, full("A", "200", 2.));
    assert_eq!(
        r.store.kept(&kept::kept_name("answer")),
        Some(kept::encode(&[Value::str("A")], &Value::str("fresh")).as_slice())
    );
    assert_eq!(answer_writes(&r), 1);
    assert!(r.data_ready().unwrap().is_none());
}

#[test]
fn an_identity_mismatch_discards_the_seed_and_changing_back_does_not_readmit_it() {
    let mut r = seeded();
    r.act("car", vec![Value::str("B")]).unwrap();
    shows(&r, "loading");
    assert!(!state(&r).kept_seed);
    r.act("car", vec![Value::str("A")]).unwrap();
    r.act("minute", vec![Value::str("200")]).unwrap();
    shows(&r, "loading");
    assert!(!state(&r).kept_seed);
    assert!(r.data.asks.is_empty());
    assert_eq!(answer_writes(&r), 0);
}

#[test]
fn refusal_before_readiness_restores_the_seed_and_its_identity_eligibility() {
    let mut r = seeded();
    let before = r.kernel().export(None).unwrap();
    assert!(matches!(
        r.act("refuse", vec![Value::str("B")]),
        Err(RunnerError::Evaluation { .. })
    ));
    assert_eq!(r.kernel().export(None).unwrap(), before);
    shows(&r, "kept");
    assert!(state(&r).kept_seed);
    assert_eq!(state(&r).args, [Value::str("A")]);
    r.act("minute", vec![Value::str("200")]).unwrap();
    shows(&r, "kept");
    assert!(state(&r).kept_seed);
    provisional(&r);
}

#[test]
fn an_activation_answer_outside_its_shape_fails_it_and_keeps_nothing() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.value = Value::Bool(false);
    // The answer outside its shape fails the resource, not the activation,
    // which commits: the seed still shows, is not eligible (D4), and
    // nothing is persisted.
    assert!(r.data_ready().is_ok());
    shows(&r, "kept");
    assert!(r
        .failed_resources()
        .iter()
        .any(|(name, _)| *name == "answer"));
    assert!(!state(&r).kept_seed);
    assert!(r.resources[0].stale);
    assert_eq!(answer_writes(&r), 0);
    r.data.value = Value::str("valid");
    r.data_ready().unwrap();
    shows(&r, "valid");
    assert_eq!(answer_writes(&r), 1);
}

#[test]
fn async_activation_is_provisional_and_a_context_change_supersedes_its_full_request() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.later = true;
    r.data_ready().unwrap();
    let first = r.take_requests().remove(0);
    // The launch's own ask, not a refresh (LLP 1162.000 D1).
    assert!(!first.forced);
    let first = first.ticket;
    shows(&r, "kept");
    assert!(
        !state(&r).kept_seed,
        "the committed activation consumes admission"
    );
    assert_eq!(state(&r).args, [Value::str("A")]);
    assert_eq!(r.pending[0].args, full("A", "100", 0.));
    provisional(&r);
    r.act("tick", vec![Value::Number(1.)]).unwrap();
    assert_eq!(r.data.asks.len(), 1, "an identical full ask is reused");
    r.act("minute", vec![Value::str("200")]).unwrap();
    let second = r.take_requests().remove(0).ticket;
    assert_ne!(first, second);
    assert!(!r.holds(first));
    assert_eq!(r.pending[0].args, full("A", "200", 0.));
    assert_eq!(state(&r).args, [Value::str("A")]);
    provisional(&r);
    assert!(r
        .fulfill(first, Outcome::Storage(vec![]))
        .unwrap()
        .is_none());
    assert!(r.data.parses.is_empty());
    provisional(&r);
    r.fulfill(second, Outcome::Storage(vec![])).unwrap();
    shows(&r, "fresh");
    assert_eq!(r.data.parses, [full("A", "200", 0.)]);
    assert_eq!(state(&r).args, full("A", "200", 0.));
    assert_eq!(answer_writes(&r), 1);
    assert!(r.carry().resources.iter().any(|(n, ..)| n == "answer"));
    assert!(r
        .document_checkpoint("/")
        .answers
        .iter()
        .any(|(n, ..)| n == "answer"));
}

#[test]
fn identical_transport_keeps_its_ticket_but_parses_with_the_latest_full_arguments() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.later = true;
    r.data.same_request = true;
    r.data_ready().unwrap();
    let ticket = r.take_requests().remove(0).ticket;
    r.act("minute", vec![Value::str("200")]).unwrap();
    r.act("revision", vec![Value::Number(2.)]).unwrap();
    assert_eq!(r.data.asks.len(), 3);
    assert!(r.take_requests().is_empty());
    assert!(r.holds(ticket));
    assert_eq!(r.pending[0].args, full("A", "200", 2.));
    provisional(&r);
    r.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    assert_eq!(r.data.parses, [full("A", "200", 2.)]);
    assert_eq!(state(&r).args, full("A", "200", 2.));
    assert_eq!(answer_writes(&r), 1);
}

#[test]
fn failed_activation_writes_nothing_and_only_the_full_failed_arguments_suppress_retry() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.later = true;
    r.data.fail = true;
    r.data_ready().unwrap();
    let ticket = r.take_requests().remove(0).ticket;
    r.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    assert!(!r.has_pending());
    assert_eq!(r.resources[0].failed_args, Some(full("A", "100", 0.)));
    assert!(!state(&r).kept_seed);
    shows(&r, "kept");
    provisional(&r);
    r.act("tick", vec![Value::Number(1.)]).unwrap();
    assert_eq!(r.data.asks.len(), 1);
    r.data.fail = false;
    r.act("minute", vec![Value::str("200")]).unwrap();
    assert_eq!(r.data.asks.len(), 2);
    assert!(r.resources[0].failed_args.is_none());
    let ticket = r.take_requests().remove(0).ticket;
    r.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    shows(&r, "fresh");
    assert_eq!(answer_writes(&r), 1);
}

#[test]
fn context_only_changes_reask_but_equal_answers_do_not_write_the_kept_entry_again() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.value = Value::str("kept");
    r.data_ready().unwrap();
    assert_eq!(answer_writes(&r), 0);
    r.act("minute", vec![Value::str("200")]).unwrap();
    r.act("revision", vec![Value::Number(2.)]).unwrap();
    assert_eq!(
        r.data.asks,
        [
            full("A", "100", 0.),
            full("A", "200", 0.),
            full("A", "200", 2.)
        ]
    );
    assert_eq!(answer_writes(&r), 0);
    r.data.value = Value::str("changed");
    r.act("minute", vec![Value::str("300")]).unwrap();
    assert_eq!(answer_writes(&r), 1);
    r.act("car", vec![Value::str("B")]).unwrap();
    assert_eq!(
        answer_writes(&r),
        2,
        "identity is persisted even for an equal value"
    );
}

#[test]
fn no_with_preserves_entry_bytes_and_requires_all_arguments_to_match() {
    let old_args = full("A", "100", 0.);
    let snapshot = entry(&old_args, &Value::str("kept"));
    let old_bytes = snapshot[0].1.clone();
    let mut r = boot(plan(0, false), Source::default(), snapshot);
    shows(&r, "kept");
    assert_eq!(state(&r).args, old_args);
    r.data.ready = true;
    r.data.value = Value::str("kept");
    r.data_ready().unwrap();
    assert_eq!(
        r.store.kept(&kept::kept_name("answer")),
        Some(old_bytes.as_slice())
    );
    assert_eq!(answer_writes(&r), 0);
    r.act("minute", vec![Value::str("200")]).unwrap();
    assert_eq!(answer_writes(&r), 1);
    assert_eq!(
        r.store.kept(&kept::kept_name("answer")),
        Some(kept::encode(&full("A", "200", 0.), &Value::str("kept")).as_slice())
    );
    let mismatch = boot(
        plan(0, false),
        Source::default(),
        entry(&full("A", "yesterday", 0.), &Value::str("kept")),
    );
    shows(&mismatch, "loading");
}

#[test]
fn an_empty_call_keeps_one_answer_and_still_passes_all_context_to_the_source() {
    let mut r = boot(
        plan(2, true),
        Source::default(),
        entry(&[], &Value::str("kept")),
    );
    shows(&r, "kept");
    r.act("minute", vec![Value::str("200")]).unwrap();
    shows(&r, "kept");
    assert!(state(&r).args.is_empty());
    r.data.ready = true;
    r.data_ready().unwrap();
    assert_eq!(r.data.asks, [vec![Value::str("200"), Value::Number(0.)]]);
    assert_eq!(
        r.store.kept(&kept::kept_name("answer")),
        Some(kept::encode(&[], &Value::str("fresh")).as_slice())
    );
}

#[test]
fn damaged_wrong_length_wrong_identity_and_wrong_shape_entries_use_the_fallback() {
    let mut snapshots = vec![vec![(kept::kept_name("answer"), "damaged".into())]];
    for (args, value) in [
        (vec![], Value::str("kept")),
        (full("A", "100", 0.), Value::str("kept")),
        (vec![Value::str("B")], Value::str("kept")),
        (vec![Value::str("A")], Value::Bool(true)),
        (
            vec![Value::str("A")],
            Value::str(&"x".repeat(kept::MAX_KEPT_BYTES)),
        ),
    ] {
        snapshots.push(entry(&args, &value));
    }
    for snapshot in snapshots {
        let r = boot(plan(2, false), Source::default(), snapshot);
        shows(&r, "loading");
        assert!(!state(&r).kept_seed);
        assert_eq!(answer_writes(&r), 0);
    }
}

#[test]
fn the_kept_budget_counts_identity_and_value_but_not_context() {
    let mut r = seeded();
    let large = Value::str(&"x".repeat(kept::MAX_KEPT_BYTES));
    r.act("minute", vec![large.clone()]).unwrap();
    r.data.ready = true;
    r.data_ready().unwrap();
    assert_eq!(r.data.asks[0][1], large);
    assert_eq!(
        answer_writes(&r),
        1,
        "large context is absent from the entry"
    );
    let kept_answer = |r: &Runner<Source>| r.store.kept(&kept::kept_name("answer")).is_some();
    assert!(kept_answer(&r));
    r.act("car", vec![large.clone()]).unwrap();
    assert!(
        !kept_answer(&r),
        "large identity exceeds the entry budget, and the older answer is forgotten rather than shown stale"
    );
    assert_eq!(answer_writes(&r), 2, "the forgetting is a write");
    r.act("car", vec![Value::str("A")]).unwrap();
    assert!(kept_answer(&r));
    r.data.value = large;
    r.act("car", vec![Value::str("B")]).unwrap();
    assert!(!kept_answer(&r), "large answer exceeds the entry budget");
    let said: Vec<&str> = r
        .journal()
        .filter(|l| l.contains("too big to keep:"))
        .collect();
    assert_eq!(
        said.len(),
        1,
        "an answer too big to keep is said once: {said:?}"
    );
    assert!(
        said[0].contains("more than 262144 bytes (256 KiB)") && said[0].contains("under 256 KiB"),
        "{}",
        said[0]
    );
}

#[test]
fn carried_and_document_answers_keep_full_argument_admission() {
    for args in [vec![Value::str("A")], full("A", "yesterday", 0.)] {
        let carried = Carried {
            resources: vec![(
                "answer".into(),
                "answer".into(),
                args.clone(),
                Value::str("carried"),
            )],
            ..Default::default()
        };
        let reloaded = Runner::boot_carrying(
            plan(2, false),
            Source::default(),
            Kernel::with_monospace(),
            &carried,
            Default::default(),
            "/",
        )
        .unwrap();
        shows(&reloaded, "loading");
        assert!(!state(&reloaded).kept_seed);
        let checkpoint = super::Checkpoint {
            answers: vec![(
                "answer".into(),
                "answer".into(),
                args,
                Value::str("rendered"),
            )],
            ..Default::default()
        };
        let adopted = Runner::boot_checkpoint(
            plan(2, false),
            Source::default(),
            Kernel::with_monospace(),
            &checkpoint,
            vec![],
            Default::default(),
            Default::default(),
            "/",
        )
        .unwrap();
        shows(&adopted, "loading");
        assert!(!state(&adopted).kept_seed);
    }
}

/// A page's answer asked again at `data_ready`, here an open stream's, is the
/// rendered page's value: a fresh answer that differs is journaled as the
/// page's, never as the last session's (LLP 1048.000 D6, LLP 1102 §3.17).
#[test]
fn a_page_answer_asked_again_is_journaled_as_the_pages() {
    let checkpoint = super::Checkpoint {
        answers: vec![(
            "answer".into(),
            "answer".into(),
            full("A", "100", 0.),
            Value::str("rendered"),
        )],
        open: vec![0],
        ..Default::default()
    };
    let mut r = Runner::boot_checkpoint(
        plan(2, false),
        Source::default(),
        Kernel::with_monospace(),
        &checkpoint,
        vec![],
        Default::default(),
        Default::default(),
        "/",
    )
    .unwrap();
    shows(&r, "rendered");
    assert!(r.resources[0].stale && state(&r).from_page && !state(&r).kept_seed);
    r.data.ready = true;
    assert!(r.data_ready().unwrap().is_some());
    assert_eq!(r.data.asks, [full("A", "100", 0.)]);
    shows(&r, "fresh");
    assert!(!state(&r).from_page);
    let journal: Vec<_> = r.journal().collect();
    assert!(
        journal.iter().any(|l| l.ends_with("answer answered differently from the page's answer: the first frame showed the rendered page's value until its source answered")),
        "{journal:?}"
    );
    assert!(
        !journal.iter().any(|l| l.contains("last session")),
        "{journal:?}"
    );
}

/// A value a reload carried is the replaced runner's, neither the page's nor
/// kept: asked again at `data_ready`, a fresh answer that differs writes no
/// line naming either.
#[test]
fn a_carried_value_asked_again_is_journaled_as_neither_kept_nor_the_pages() {
    let carried = Carried {
        resources: vec![(
            "answer".into(),
            "answer".into(),
            full("A", "100", 0.),
            Value::str("carried"),
        )],
        ..Default::default()
    };
    let mut r = Runner::boot_carrying(
        plan(2, false),
        Source::default(),
        Kernel::with_monospace(),
        &carried,
        Default::default(),
        "/",
    )
    .unwrap();
    shows(&r, "carried");
    assert!(r.resources[0].stale && !state(&r).from_page && !state(&r).kept_seed);
    r.data.ready = true;
    assert!(r.data_ready().unwrap().is_some());
    shows(&r, "fresh");
    let journal: Vec<_> = r.journal().collect();
    assert!(
        !journal.iter().any(|l| l.contains("answered differently")),
        "{journal:?}"
    );
}

#[test]
fn a_ready_source_gets_no_kept_seed_even_when_its_first_answer_is_slow() {
    let mut r = boot(
        plan(2, false),
        Source {
            ready: true,
            later: true,
            ..Default::default()
        },
        entry(&[Value::str("A")], &Value::str("kept")),
    );
    shows(&r, "loading");
    assert!(!state(&r).kept_seed);
    assert_eq!(r.data.asks, [full("A", "100", 0.)]);
    let ticket = r.take_requests().remove(0).ticket;
    r.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    shows(&r, "fresh");
    assert_eq!(answer_writes(&r), 0, "ready-at-boot sources keep nothing");
}

#[test]
fn runner_owned_facts_forget_stale_kept_answers_and_never_persist_live_values() {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let number = b.primitive(TypeKind::Number);
    let time = b.record("Time", &[("epochAtZero", number)]);
    let answer = b.resource("answer", "exactTime", &[], time, None);
    b.set_resource_reader(answer, true);
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    let mut r = boot(
        b.finish().unwrap(),
        Source::default(),
        entry(&[], &Value::record(vec![Value::Number(999.)])),
    );
    assert_eq!(
        r.resource("answer"),
        Some(&Value::record(vec![Value::Number(0.)]))
    );
    assert!(!state(&r).kept_seed);
    r.set_time(1000., 0.).unwrap();
    assert_eq!(
        r.resource("answer"),
        Some(&Value::record(vec![Value::Number(1000.)]))
    );
    let writes: Vec<_> = r
        .store
        .writes()
        .iter()
        .filter(|w| w.name == kept::kept_name("answer"))
        .collect();
    assert_eq!(writes.len(), 1, "only the stale entry's removal");
    assert!(writes[0].value.is_none());
    assert!(r.store.kept(&kept::kept_name("answer")).is_none());
    assert!(r.data.asks.is_empty());
}

#[test]
fn only_explicitly_kept_surface_facts_retain_a_launch_snapshot() {
    for source in exact_plan::RUNNER_OWNED_SOURCES {
        let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        let number = b.primitive(TypeKind::Number);
        let record = b.record("Record", &[("value", number)]);
        let name = b.str("world");
        let mut arg = Asm::new();
        arg.str(name);
        let arg = b.code(arg);
        let row = b.resource("answer", source, &[arg], record, None);
        b.set_resource_reader(row, true);
        b.surface("world", &[]);
        b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
        let mut plan = b.finish().unwrap();
        let snapshot = entry(
            &[Value::str("world")],
            &Value::record(vec![Value::Number(9.)]),
        );
        for keep in [false, true] {
            plan.resources[0].keep = keep;
            let allowed = keep && *source == crate::surface_record::SOURCE;
            assert_eq!(
                kept::kept_surface(&plan, 0),
                allowed,
                "{source}, keep={keep}"
            );
            assert_eq!(
                kept::obsolete(&plan, snapshot.iter().map(|(name, _)| name)).is_empty(),
                allowed,
                "{source}, keep={keep}"
            );
            let decoded = Plan::decode(&plan.encode()).unwrap();
            assert_eq!(
                kept::kept_surface(&decoded, 0),
                allowed,
                "{source}, keep={keep}"
            );
        }
        plan.resources[0].transient = true;
        assert!(!kept::kept_surface(&plan, 0), "{source}");
        assert!(
            !kept::obsolete(&plan, snapshot.iter().map(|(name, _)| name)).is_empty(),
            "{source}"
        );
        let decoded = Plan::decode(&plan.encode()).unwrap();
        assert!(!kept::kept_surface(&decoded, 0), "{source}");
        plan.resources[0].transient = false;
        plan.surfaces = Default::default();
        assert!(
            !kept::kept_surface(&plan, 0),
            "a kept reader needs a declared surface: {source}"
        );
        assert!(
            !kept::obsolete(&plan, snapshot.iter().map(|(name, _)| name)).is_empty(),
            "{source}"
        );
    }
}

#[test]
fn a_cold_boot_forgets_kept_answers_no_declared_reader_seeds() {
    // `answer` is a declared reader; `gone` names no resource, as after a
    // reader is removed or made transient (the Brooks port's Health summary).
    let mut snapshot = entry(&[Value::str("A")], &Value::str("kept"));
    let gone = kept::kept_name("gone");
    snapshot.push((gone.clone(), kept::encode(&[], &Value::str("private"))));
    let r = boot(plan(2, false), Source::default(), snapshot);
    shows(&r, "kept");
    assert_eq!(r.store.kept(&gone), None);
    let removed: Vec<_> = r
        .store
        .writes()
        .iter()
        .filter(|w| w.value.is_none())
        .map(|w| w.name.as_str())
        .collect();
    assert_eq!(removed, [gone.as_str()]);
    assert_eq!(answer_writes(&r), 0);
}

/// What a host leaves out of its snapshot (past `Store::KEPT_TOTAL_BYTES`)
/// it names after the boot, and what the boot would have forgotten is.
#[test]
fn a_cold_boot_forgets_the_kept_entries_the_host_did_not_read() {
    let removed = |r: &Runner<Source>| -> Vec<String> {
        (r.store.writes().iter())
            .filter(|w| w.value.is_none())
            .map(|w| w.name.clone())
            .collect()
    };
    let (answer, gone) = (kept::kept_name("answer"), kept::kept_name("gone"));
    let mut r = seeded();
    r.forget_unread_kept(&[answer.clone(), gone.clone()]);
    shows(&r, "kept");
    assert_eq!(removed(&r), [gone], "a read entry stays");
    let mut transient = plan(2, false);
    transient.resources[0].transient = true;
    let mut r = boot(transient, Source::default(), Vec::new());
    r.forget_unread_kept(std::slice::from_ref(&answer));
    assert_eq!(
        removed(&r),
        std::slice::from_ref(&answer),
        "a transient reader's"
    );
    let source = Source {
        private: Some("health-read"),
        ..Source::default()
    };
    let mut r = boot(plan(2, false), source, Vec::new());
    r.forget_unread_kept(std::slice::from_ref(&answer));
    assert_eq!(removed(&r), [answer], "an app that keeps no answers");
}

/// The sources this runner answers are the plan's list, the one the web
/// build reads too.
#[test]
fn the_runner_answers_exactly_the_plan_s_own_sources() {
    let mut answered = [
        crate::delivery::SOURCE,
        crate::viewport::SOURCE,
        crate::page::SOURCE,
        crate::surface_record::SOURCE,
        crate::canvas_performance::SOURCE,
        crate::time::SOURCE,
        crate::transport::SOURCE,
        crate::midi::SOURCE,
        "exactActivities",
        "startActivity",
        "updateActivity",
        "endActivity",
    ];
    let mut listed = exact_plan::RUNNER_OWNED_SOURCES.to_vec();
    answered.sort_unstable();
    listed.sort_unstable();
    assert_eq!(answered.to_vec(), listed);
}

#[test]
fn a_kept_seed_failed_by_a_refused_activation_stays_failed_across_context() {
    let mut r = seeded();
    r.data.ready = true;
    r.data.value = Value::str("valid");
    // Activation refused by the app itself: the seed fails for its
    // identifying arguments, and a context change asks nothing.
    r.give_up(&[0], &RunnerError::Cycle);
    assert!(r.resources[0].failed_args.is_some());
    let asks = r.data.asks.len();
    r.act("minute", vec![Value::str("300")]).unwrap();
    assert_eq!(r.data.asks.len(), asks);
    assert!(r.resources[0].failed_args.is_some());
    shows(&r, "kept");
}

#[test]
fn a_refused_commit_does_not_forget_a_kept_answer() {
    let mut r = seeded();
    r.data.ready = true;
    r.data_ready().unwrap();
    let kept_answer = |r: &Runner<Source>| r.store.kept(&kept::kept_name("answer")).is_some();
    assert!(kept_answer(&r));
    r.data.value = Value::str(&"x".repeat(kept::MAX_KEPT_BYTES));
    assert!(matches!(
        r.act("refuse", vec![Value::str("B")]),
        Err(RunnerError::Evaluation { .. })
    ));
    assert!(
        kept_answer(&r),
        "the refused commit's forgetting is rolled back"
    );
    r.act("car", vec![Value::str("B")]).unwrap();
    assert!(!kept_answer(&r), "a commit that stands forgets it");
}

#[test]
fn a_refusal_after_boot_is_journaled_and_a_rolled_back_one_is_not() {
    let refused = |r: &Runner<Source>| -> Vec<String> {
        r.journal()
            .filter(|l| l.contains("did not use its kept answer"))
            .map(str::to_string)
            .collect()
    };
    let mut r = seeded();
    // A refusal the trap undoes is not said; the seed stands.
    assert!(r.act("refuse", vec![Value::str("B")]).is_err());
    assert!(refused(&r).is_empty());
    // An identity change that stands is, with the argument that differs
    // and the state it reads.
    r.act("car", vec![Value::str("C")]).unwrap();
    let lines = refused(&r);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(
            "answer did not use its kept answer: identifying argument 1 differs from the one it was kept for, reading state car"
        ),
        "{lines:?}"
    );
}

/// Three store readers of one source, none with arguments.
fn three() -> Plan {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let string = b.primitive(TypeKind::String);
    for name in ["a", "b", "c"] {
        let r = b.resource(name, "answer", &[], string, Some(&Value::str("loading")));
        b.set_resource_reader(r, true);
        b.set_resource_initial_args(r, &[]);
    }
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    b.finish().unwrap()
}

/// Three store readers whose first identity has a caller-chosen length.
fn three_with_identity(first: &str) -> Plan {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let string = b.primitive(TypeKind::String);
    for (name, identity) in [("a", first), ("b", "b"), ("c", "c")] {
        let value = b.str(identity);
        let mut arg = Asm::new();
        arg.str(value);
        let arg = b.code(arg);
        let r = b.resource(name, "answer", &[arg], string, Some(&Value::str("loading")));
        b.set_resource_reader(r, true);
        b.set_resource_initial_args(r, &[Value::str(identity)]);
    }
    b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    b.finish().unwrap()
}

#[test]
fn kept_answers_over_their_total_forget_the_longest_other() {
    let source = Source {
        value: Value::str(&"x".repeat(200 * 1024)),
        ..Source::default()
    };
    let mut r = boot(three(), source, Vec::new());
    r.data.ready = true;
    r.data_ready().unwrap();
    let kept: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .filter(|n| r.store.kept(&kept::kept_name(n)).is_some())
        .collect();
    assert_eq!(kept, ["b", "c"], "the first kept is forgotten for the last");
    let total: usize = r.store.kept_lengths().iter().map(|(_, n)| n).sum();
    assert!(total <= kept::KEPT_TOTAL_BYTES, "{total}");
    let said: Vec<_> = r
        .journal()
        .filter(|l| l.contains("kept answers are at most 512 KiB together"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains(
            "forgot `a`'s kept answer to keep `c`'s, so the next launch shows `a`'s placeholder"
        ),
        "{}",
        said[0]
    );
}

#[test]
fn an_admitted_seed_with_invalid_unchanged_arguments_says_why() {
    let snapshot = vec![(kept::kept_name("a"), kept::encode(&[], &Value::str("kept")))];
    let mut r = boot(three(), Source::default(), snapshot);
    let mut states: Vec<_> = r
        .resources
        .iter_mut()
        .map(|resource| resource.state.take())
        .collect();
    r.admit_kept(0, &[], false, false, &mut states);
    let line = r
        .keeping
        .refused
        .iter()
        .find_map(|(i, line, _)| (*i == 0).then_some(line))
        .unwrap();
    assert!(line.ends_with("a did not use its kept answer: its request arguments are invalid"));
}

#[test]
fn eviction_diagnostics_do_not_measure_identifying_arguments() {
    let evicted = |identity: &str| {
        let source = Source {
            value: Value::str(&"x".repeat(200 * 1024)),
            ..Source::default()
        };
        let mut r = boot(three_with_identity(identity), source, Vec::new());
        r.data.ready = true;
        r.data_ready().unwrap();
        let line = r
            .journal()
            .find(|line| line.contains("kept answers are at most 512 KiB together"))
            .unwrap()
            .to_owned();
        line
    };
    assert_eq!(evicted("short"), evicted(&"private".repeat(40)));
}

/// `resource … transient` (LLP 1156.005 D4): the answer is neither shown
/// from the store at launch nor written there, and an entry an earlier build
/// kept is forgotten at boot.
#[test]
fn a_transient_resource_keeps_nothing_and_forgets_what_was_kept() {
    let mut transient = plan(0, false);
    transient.resources[0].transient = true;
    let snapshot = entry(&full("A", "100", 0.), &Value::str("kept"));
    let mut r = boot(transient, Source::default(), snapshot);
    shows(&r, "loading");
    assert_eq!(r.store.kept(&kept::kept_name("answer")), None);
    // The one write is the boot's forgetting.
    let forgotten = answer_writes(&r);
    r.data.ready = true;
    r.data.value = Value::str("fresh");
    r.data_ready().unwrap();
    shows(&r, "fresh");
    r.act("minute", vec![Value::str("200")]).unwrap();
    assert_eq!(answer_writes(&r), forgotten);
    assert_eq!(r.store.kept(&kept::kept_name("answer")), None);
}

#[test]
fn baked_resource_survives_failed_refresh_in_document_checkpoint_and_reopen() {
    let make_store_source = || Source {
        ready: true,
        later: true,
        fail: true,
        ..Source::default()
    };

    // A store reader's compiled fallback stays out of document checkpoints (LLP 1027 D4).
    let mut reader_plan = plan(0, false);
    let mut b = PlanBuilder::from_plan(reader_plan);
    b.set_resource_initial(exact_plan::ResourcesId(0), &Value::str("baked"));
    b.set_resource_initial_args(exact_plan::ResourcesId(0), &full("A", "100", 0.));
    reader_plan = b.finish().unwrap();
    let mut reader_render = boot(reader_plan, make_store_source(), Vec::new());
    let ticket = reader_render.take_requests().remove(0).ticket;
    reader_render
        .fulfill(ticket, Outcome::Storage(vec![]))
        .unwrap();
    let reader_cp = reader_render.document_checkpoint("/");
    assert!(reader_cp.answers.iter().all(|(n, ..)| n != "answer"));

    // An ordinary (non-store-reading) baked resource whose live refresh fails retains its baked value in `answers` and `open`.
    struct PlainSource;
    impl DataSource for PlainSource {
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Ok(Value::str("baked"))
        }
        fn answer(
            &mut self,
            _: &mut Store,
            source: &str,
            _: &[Value],
        ) -> Result<Answer, DataError> {
            if source == "guard" {
                return Ok(Answer::Now(Value::Number(1.)));
            }
            Ok(Answer::Later(Request::get("https://example.test/live")))
        }
        fn parse(
            &mut self,
            _: &mut Store,
            _: &str,
            _: &[Value],
            _: Outcome,
        ) -> Result<Answer, DataError> {
            Err(DataError::Unavailable("api down".into()))
        }
        fn grants(&self) -> &str {
            "net.fetch https://example.test/\n"
        }
    }

    let mut baked = plan(0, false);
    let mut b = PlanBuilder::from_plan(baked);
    b.set_resource_reader(exact_plan::ResourcesId(0), false);
    b.set_resource_initial(exact_plan::ResourcesId(0), &Value::str("baked"));
    b.set_resource_initial_args(exact_plan::ResourcesId(0), &full("A", "100", 0.));
    baked = b.finish().unwrap();

    let mut render = Runner::boot(
        baked,
        PlainSource,
        Kernel::with_monospace(),
        crate::Viewport::sized(390., 844.),
        "/",
    )
    .unwrap();
    render.act("refresh", vec![]).unwrap();
    let ticket = render.take_requests().remove(0).ticket;
    render.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    assert_eq!(render.resource("answer"), Some(&Value::str("baked")));
    let cp = render.document_checkpoint("/");
    let idx = cp.answers.iter().position(|(n, ..)| n == "answer").unwrap();
    assert_eq!(cp.answers[idx].3, Value::str("baked"));
    assert!(cp.open.contains(&idx));

    // Client boot from that checkpoint keeps the baked value when its own refresh fails too.
    let mut unbaked = plan(0, false);
    let mut b = PlanBuilder::from_plan(unbaked);
    b.set_resource_reader(exact_plan::ResourcesId(0), false);
    unbaked = b.finish().unwrap();
    let mut client = Runner::boot_checkpoint(
        unbaked,
        PlainSource,
        Kernel::with_monospace(),
        &cp,
        Vec::new(),
        crate::delivery::Delivery::default(),
        crate::Viewport::sized(390., 844.),
        "/",
    )
    .unwrap();
    let ticket = client.take_requests().remove(0).ticket;
    client.fulfill(ticket, Outcome::Storage(vec![])).unwrap();
    assert_eq!(client.resource("answer"), Some(&Value::str("baked")));
    assert!(client.resources[0].failed_args.is_some());
}
