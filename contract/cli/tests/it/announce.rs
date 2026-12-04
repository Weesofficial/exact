//! @ref LLP 1016.002 — the device says a topic changed; the answers that
//! watch it are asked again, and nothing else is.
use crate::source::{boxed, Read, Source};
use exact_kernel::Kernel;
use exact_runner::{Answer, DataError, DataSource, Native, Runner, Store, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Device {
    level: Arc<AtomicUsize>,
    asks: usize,
    native: Native,
}

impl DataSource for Device {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::Unavailable("answers only with the store".into()))
    }
    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        _: &[Value],
    ) -> Result<Answer, DataError> {
        self.asks += 1;
        let text = match source {
            "meter" => {
                store.observe_topic("meter");
                format!("level {}", self.level.load(Ordering::SeqCst))
            }
            _ => "still".into(),
        };
        Ok(Answer::Now(Value::record(vec![Value::str(&text)])))
    }
    fn native(&self) -> Option<Native> {
        Some(self.native.clone())
    }
}

const APP: &str = "shape Line\n  text: string\ncomponent App\n  resource meter = meter() as shape Line\n  resource other = other() as shape Line\n  view\n    column\n      text meter.text testId=\"meter\"\n      text other.text testId=\"other\"\n";

fn text(r: &mut Runner<Source>, id: &str) -> String {
    let key = r.kernel().find_by_test_id(id)[0];
    let node = r.kernel().node_by_key(key).unwrap();
    node.props
        .str(exact_kernel::PropId::Text)
        .unwrap_or("")
        .to_string()
}

#[test]
fn an_announced_topic_asks_again_exactly_the_answers_that_watch_it() {
    let level = Arc::new(AtomicUsize::new(1));
    let native = Native::default();
    let device = || Device {
        level: level.clone(),
        asks: 0,
        native: native.clone(),
    };
    let plan = contract::compile(APP).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(device()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(text(&mut r, "meter"), "level 1");
    let woken = Arc::new(AtomicUsize::new(0));
    let wake = woken.clone();
    r.listen(Arc::new(move || {
        wake.fetch_add(1, Ordering::SeqCst);
    }));
    let asks = r.source::<Device>().asks;
    // From the device's own thread, twice before the host applies: one re-ask.
    level.store(7, Ordering::SeqCst);
    let announcer = native.clone();
    std::thread::spawn(move || {
        announcer.changed("meter");
        announcer.changed("meter");
    })
    .join()
    .unwrap();
    assert!(woken.load(Ordering::SeqCst) >= 1, "the host was woken");
    assert!(r.has_announced());
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none());
    assert_eq!(receipts.len(), 1);
    assert_eq!(text(&mut r, "meter"), "level 7");
    assert_eq!(text(&mut r, "other"), "still");
    assert_eq!(
        r.source::<Device>().asks,
        asks + 1,
        "only the watching answer is asked"
    );
    // A topic nothing watches commits nothing.
    native.changed("weather");
    assert!(r.apply_announced().0.is_empty());
}

/// A worker turn that watches a topic and then yields another request (a
/// long native call) still watches it: the topic was lost with the yield.
#[test]
fn a_topic_watched_before_a_yield_is_kept() {
    use exact_runner::{Outcome, Request, Response};
    struct Yielding {
        asks: usize,
        native: Native,
    }
    impl DataSource for Yielding {
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::Unavailable("answers only with the store".into()))
        }
        fn answer(
            &mut self,
            _: &mut Store,
            source: &str,
            _: &[Value],
        ) -> Result<Answer, DataError> {
            if source == "waiting" {
                return Ok(Answer::Now(Value::record(vec![Value::str("…")])));
            }
            self.asks += 1;
            Ok(Answer::Later(Request::get("https://first.test/")))
        }
        fn parse(
            &mut self,
            store: &mut Store,
            _: &str,
            _: &[Value],
            outcome: Outcome,
        ) -> Result<Answer, DataError> {
            let Outcome::Response(r) = outcome else {
                unreachable!()
            };
            if r.body == b"first" {
                store.observe_topic("meter");
                return Ok(Answer::Later(Request::get("https://second.test/")));
            }
            Ok(Answer::Now(Value::record(vec![Value::str("landed")])))
        }
        fn native(&self) -> Option<Native> {
            Some(self.native.clone())
        }
    }
    const ONE: &str = "shape Line\n  text: string\ncomponent App\n  resource meter = meter() as shape Line else waiting()\n  view\n    text meter.text\n";
    let native = Native::default();
    let source = Yielding {
        asks: 0,
        native: native.clone(),
    };
    let mut r = Runner::boot(
        contract::compile(ONE).unwrap(),
        boxed(source),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.listen(Arc::new(|| {}));
    let reply = |body: &[u8]| {
        Outcome::Response(Response {
            status: 200,
            headers: vec![],
            body: body.to_vec(),
        })
    };
    let first = r.take_requests()[0].ticket;
    r.fulfill(first, reply(b"first")).unwrap();
    let second = r.take_requests()[0].ticket;
    r.fulfill(second, reply(b"second")).unwrap();
    let asks = r.source::<Yielding>().asks;
    native.changed("meter");
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none());
    assert_eq!(receipts.len(), 1);
    assert_eq!(
        r.source::<Yielding>().asks,
        asks + 1,
        "the announcement asked again"
    );
}

#[test]
fn a_refused_answer_restores_the_standing_answers_topics() {
    use exact_runner::{Outcome, Request, Response};
    struct Watching {
        later: bool,
        asks: usize,
        native: Native,
    }
    impl DataSource for Watching {
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            unreachable!()
        }
        fn answer(
            &mut self,
            store: &mut Store,
            _: &str,
            args: &[Value],
        ) -> Result<Answer, DataError> {
            self.asks += 1;
            if args[0].as_bool() == Some(true) {
                if self.later {
                    return Ok(Answer::Later(Request::get("https://meter.test/")));
                }
                // Read `B`, then a refusal: an unknown source refuses the
                // commit, where an answer outside the shape would fail the
                // resource and let the commit stand.
                store.observe_topic("B");
                return Err(DataError::UnknownSource("meter".into()));
            }
            store.observe_topic("A");
            Ok(Answer::Now(Value::record(vec![Value::str("standing")])))
        }
        fn parse(
            &mut self,
            store: &mut Store,
            _: &str,
            _: &[Value],
            _: Outcome,
        ) -> Result<Answer, DataError> {
            store.observe_topic("B");
            Ok(Answer::Now(Value::Bool(false)))
        }
        fn native(&self) -> Option<Native> {
            Some(self.native.clone())
        }
    }
    let src = "shape Line\n  text: string\ncomponent App\n  state changed = false\n  resource meter = meter(changed) as shape Line\n  action change\n    changed = true\n  view\n    text meter.text\n";
    for later in [false, true] {
        let native = Native::default();
        let mut r = Runner::boot(
            contract::compile(src).unwrap(),
            boxed(Watching {
                later,
                asks: 0,
                native: native.clone(),
            }),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        r.listen(Arc::new(|| {}));
        if later {
            r.act("change", vec![]).unwrap();
            let ticket = r.take_requests()[0].ticket;
            r.fulfill(
                ticket,
                Outcome::Response(Response {
                    status: 200,
                    headers: vec![],
                    body: vec![],
                }),
            )
            .unwrap();
            // The failed parse's topic must not join the pending answer's topics.
            native.changed("B");
            assert!(r.apply_announced().0.is_empty());
        } else {
            assert!(r.act("change", vec![]).is_err());
            assert_eq!(r.slot("changed"), Some(&Value::Bool(false)));
            assert_eq!(
                r.watched_topics(),
                ["A"],
                "the refused answer's `B` is gone"
            );
            let asks = r.source::<Watching>().asks;
            native.changed("A");
            let (receipts, error) = r.apply_announced();
            assert!(error.is_none());
            assert_eq!(receipts.len(), 1);
            assert_eq!(r.source::<Watching>().asks, asks + 1);
            native.changed("B");
            assert!(r.apply_announced().0.is_empty());
        }
    }
}

#[test]
fn rust_data_source_changes_coalesces_isolates_prefixes_and_retires_stale_handles() {
    use exact_runner::{Changed, Outcome, Request, Response};
    use std::sync::Mutex;

    struct RustFeed {
        value: Arc<AtomicUsize>,
        asks: Arc<AtomicUsize>,
        later: Arc<std::sync::atomic::AtomicBool>,
        changed: Arc<Mutex<Option<Changed>>>,
    }
    impl DataSource for RustFeed {
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::Unavailable("answers only with the store".into()))
        }
        fn answer(
            &mut self,
            store: &mut Store,
            source: &str,
            _: &[Value],
        ) -> Result<Answer, DataError> {
            match source {
                "feed" => {
                    self.asks.fetch_add(1, Ordering::SeqCst);
                    store.observe_topic("alpha");
                    store.observe_topic("beta");
                    if self.later.load(Ordering::SeqCst) {
                        return Ok(Answer::Later(Request::get("https://feed.test/")));
                    }
                    let text = format!("v{}", self.value.load(Ordering::SeqCst));
                    Ok(Answer::Now(Value::record(vec![Value::str(&text)])))
                }
                "prefixed" => {
                    store.observe_topic("exact-emitted:fake");
                    store.observe_topic("\0source:feed");
                    let text = format!("p{}", self.value.load(Ordering::SeqCst));
                    Ok(Answer::Now(Value::record(vec![Value::str(&text)])))
                }
                _ => Ok(Answer::Now(Value::record(vec![Value::str("still")]))),
            }
        }
        fn parse(
            &mut self,
            store: &mut Store,
            _: &str,
            _: &[Value],
            _: Outcome,
        ) -> Result<Answer, DataError> {
            store.observe_topic("alpha");
            store.observe_topic("beta");
            let text = format!("v{}", self.value.load(Ordering::SeqCst));
            Ok(Answer::Now(Value::record(vec![Value::str(&text)])))
        }
        fn changes(&mut self, changed: Changed) {
            *self.changed.lock().unwrap() = Some(changed);
        }
    }

    const SRC: &str = "shape Line\n  text: string\ncomponent App\n  resource feed = feed() as shape Line\n  resource prefixed = prefixed() as shape Line\n  resource other = other() as shape Line\n  view\n    column\n      text feed.text testId=\"feed\"\n      text prefixed.text testId=\"prefixed\"\n      text other.text testId=\"other\"\n";

    let value = Arc::new(AtomicUsize::new(1));
    let asks = Arc::new(AtomicUsize::new(0));
    let later = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let handle = Arc::new(Mutex::new(None));
    let source = RustFeed {
        value: value.clone(),
        asks: asks.clone(),
        later: later.clone(),
        changed: handle.clone(),
    };
    assert!(source.native().is_none(), "no native slot required");

    let mut r = Runner::boot(
        contract::compile(SRC).unwrap(),
        boxed(source),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(text(&mut r, "feed"), "v1");
    assert_eq!(text(&mut r, "prefixed"), "p1");

    let woke1 = Arc::new(AtomicUsize::new(0));
    let w1 = woke1.clone();
    r.listen(Arc::new(move || {
        w1.fetch_add(1, Ordering::SeqCst);
    }));
    let first = handle.lock().unwrap().clone().expect("changes installed");

    // Empty topic is ignored and wakes nothing.
    first.topic("");
    assert!(!r.has_announced());
    assert_eq!(woke1.load(Ordering::SeqCst), 0);

    // Burst of repeated and multiple watched topics coalesces into one commit and one re-ask.
    let before = asks.load(Ordering::SeqCst);
    value.store(2, Ordering::SeqCst);
    let bg = first.clone();
    std::thread::spawn(move || {
        for _ in 0..8 {
            bg.topic("alpha");
        }
        bg.topic("beta");
        bg.topic("alpha");
    })
    .join()
    .unwrap();
    assert!(woke1.load(Ordering::SeqCst) >= 1);
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(receipts.len(), 1, "multi-topic announcement is one commit");
    assert_eq!(asks.load(Ordering::SeqCst), before + 1, "asked once");
    assert_eq!(text(&mut r, "feed"), "v2");
    assert_eq!(text(&mut r, "prefixed"), "p1");
    assert_eq!(text(&mut r, "other"), "still");

    // Topics matching internal control prefixes are plain topics, never control signals.
    let before = asks.load(Ordering::SeqCst);
    value.store(3, Ordering::SeqCst);
    for topic in [
        "exact-emitted:fake",
        "exact-wake-expired:fake",
        "exact-wake:fake",
        "exact-chosen:fake",
        "exact-hydrated:fake",
        "exact-stated:fake",
        "exact-claimed:fake",
        "\0source:feed",
    ] {
        first.topic(topic);
    }
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(receipts.len(), 1);
    assert_eq!(text(&mut r, "prefixed"), "p3");
    assert_eq!(
        asks.load(Ordering::SeqCst),
        before,
        "\\0source:feed must not trigger ResourceChange::Source on feed"
    );

    // D4: announcing while a request is in flight defers the re-ask until the reply lands.
    later.store(true, Ordering::SeqCst);
    value.store(4, Ordering::SeqCst);
    first.topic("alpha");
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(receipts.len(), 1);
    let first_ticket = r.take_requests()[0].ticket;
    let asks_while_pending = asks.load(Ordering::SeqCst);
    value.store(5, Ordering::SeqCst);
    first.topic("alpha");
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none(), "{error:?}");
    assert!(receipts.is_empty(), "in-flight ask is marked, not canceled");
    assert_eq!(asks.load(Ordering::SeqCst), asks_while_pending);
    later.store(false, Ordering::SeqCst);
    r.fulfill(
        first_ticket,
        Outcome::Response(Response {
            status: 200,
            headers: vec![],
            body: vec![],
        }),
    )
    .unwrap();
    assert_eq!(asks.load(Ordering::SeqCst), asks_while_pending + 1);
    assert_eq!(text(&mut r, "feed"), "v5");

    // Replacing the listener retires the earlier Changed handle.
    let woke2 = Arc::new(AtomicUsize::new(0));
    let w2 = woke2.clone();
    r.listen(Arc::new(move || {
        w2.fetch_add(1, Ordering::SeqCst);
    }));
    let second = handle.lock().unwrap().clone().expect("replacement handle");
    let w1_before = woke1.load(Ordering::SeqCst);
    first.topic("alpha");
    assert_eq!(woke1.load(Ordering::SeqCst), w1_before);
    assert_eq!(woke2.load(Ordering::SeqCst), 0);
    assert!(!r.has_announced());

    // Dropping the runner retires the live Changed handle without waking.
    drop(r);
    second.topic("alpha");
    assert_eq!(woke2.load(Ordering::SeqCst), 0);
}

#[test]
fn mixed_and_placed_forward_changes_to_rust_sources() {
    use exact_data::{Mixed, Placed};
    use exact_runner::{Changed, Placement};
    use std::sync::Mutex;

    struct Counter {
        n: Arc<AtomicUsize>,
        changed: Arc<Mutex<Vec<Changed>>>,
        native: Option<Native>,
    }
    impl DataSource for Counter {
        fn app_id(&self) -> &str {
            "test.changes"
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::Unavailable("store required".into()))
        }
        fn answer(
            &mut self,
            store: &mut Store,
            source: &str,
            _: &[Value],
        ) -> Result<Answer, DataError> {
            match source {
                "rust_val" => {
                    store.observe_topic("rust");
                    let s = format!("r{}", self.n.load(Ordering::SeqCst));
                    Ok(Answer::Now(Value::record(vec![Value::str(&s)])))
                }
                "js_val" => Ok(Answer::Now(Value::record(vec![Value::str("js")]))),
                other => Err(DataError::UnknownSource(other.into())),
            }
        }
        fn native(&self) -> Option<Native> {
            self.native.clone()
        }
        fn changes(&mut self, changed: Changed) {
            self.changed.lock().unwrap().push(changed);
        }
    }

    // 1. Mixed<J, R>: Rust side receives changes while Mixed::native() stays JS's.
    const MIXED_APP: &str = "shape Line\n  text: string\ncomponent App\n  resource r = rust_val() as shape Line\n  resource j = js_val() as shape Line\n  view\n    column\n      text r.text testId=\"r\"\n      text j.text testId=\"j\"\n";
    let js_native = Native::default();
    let js_changed = Arc::new(Mutex::new(Vec::new()));
    let rust_changed = Arc::new(Mutex::new(Vec::new()));
    let n = Arc::new(AtomicUsize::new(1));
    let mixed = Mixed::new(
        Counter {
            n: n.clone(),
            changed: js_changed.clone(),
            native: Some(js_native.clone()),
        },
        Counter {
            n: n.clone(),
            changed: rust_changed.clone(),
            native: None,
        },
        &["js_val"],
        &["rust_val"],
    )
    .unwrap();
    assert!(mixed.native().is_some());
    let mut r = Runner::boot(
        contract::compile(MIXED_APP).unwrap(),
        boxed(mixed),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(text(&mut r, "r"), "r1");
    r.listen(Arc::new(|| {}));
    assert_eq!(js_changed.lock().unwrap().len(), 1);
    let rc = rust_changed
        .lock()
        .unwrap()
        .pop()
        .expect("rust received changes");
    n.store(9, Ordering::SeqCst);
    rc.topic("rust");
    let (receipts, error) = r.apply_announced();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(receipts.len(), 1);
    assert_eq!(text(&mut r, "r"), "r9");

    // 2. Placed::new (Spawn::Move): listen before activate delivers once (no duplicate);
    //    listen after activate forwards via Job::Changes to the worker.
    let moved_changed = Arc::new(Mutex::new(Vec::new()));
    let mut placed_move = Placed::new(
        Counter {
            n: n.clone(),
            changed: moved_changed.clone(),
            native: None,
        },
        Placement::Worker,
    );
    placed_move.changes(Changed::noop());
    assert_eq!(moved_changed.lock().unwrap().len(), 1);
    placed_move.activate().unwrap();
    assert_eq!(
        moved_changed.lock().unwrap().len(),
        1,
        "Spawn::Move must not double-deliver pre-activate changes"
    );
    placed_move.changes(Changed::noop());
    // Wait for worker to process Job::Changes by checking the shared vec.
    let start = std::time::Instant::now();
    while moved_changed.lock().unwrap().len() < 2 {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // 3. Placed::built (Spawn::Build): worker instance built on activate gets
    //    pre-activate changes AND later post-activate changes.
    let built_changed = Arc::new(Mutex::new(Vec::new()));
    struct SplitBuild {
        is_worker: bool,
        worker_changed: Arc<Mutex<Vec<Changed>>>,
    }
    impl DataSource for SplitBuild {
        fn app_id(&self) -> &str {
            "test.built"
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Ok(Value::Unit)
        }
        fn changes(&mut self, changed: Changed) {
            if self.is_worker {
                self.worker_changed.lock().unwrap().push(changed);
            }
        }
    }
    fn build_worker(
        template: &SplitBuild,
        _: Arc<std::sync::atomic::AtomicBool>,
    ) -> Box<dyn FnOnce() -> Result<SplitBuild, DataError> + Send + 'static> {
        let worker_changed = template.worker_changed.clone();
        Box::new(move || {
            Ok(SplitBuild {
                is_worker: true,
                worker_changed,
            })
        })
    }
    let mut placed_build = Placed::built(
        SplitBuild {
            is_worker: false,
            worker_changed: built_changed.clone(),
        },
        Placement::Worker,
        build_worker,
    );
    placed_build.changes(Changed::noop());
    assert_eq!(built_changed.lock().unwrap().len(), 0);
    placed_build.activate().unwrap();
    let start = std::time::Instant::now();
    while built_changed.lock().unwrap().is_empty() {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    placed_build.changes(Changed::noop());
    while built_changed.lock().unwrap().len() < 2 {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
