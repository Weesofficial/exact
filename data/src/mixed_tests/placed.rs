use super::*;

#[test]
fn a_built_worker_keeps_its_template_here_and_builds_its_instance_on_the_owner() {
    fn build(
        template: &Threaded,
        _: Arc<std::sync::atomic::AtomicBool>,
    ) -> crate::placed::Obtain<Threaded> {
        let calls = template.calls.clone();
        Box::new(move || {
            calls.lock().unwrap().push(format!(
                "built:{}",
                std::thread::current().name().unwrap_or("?")
            ));
            Ok(Threaded { calls })
        })
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut placed = Placed::built(
        Threaded {
            calls: calls.clone(),
        },
        Placement::Worker,
        build,
    );
    placed.activate().unwrap();
    let mut store = Store::new("secret.keep rust\nsecret.keep shared", []);
    let t = token(placed.answer(&mut store, "now", &[]).unwrap());
    let outcome = run(placed.dispatch(t, &store));
    let v = value_of(placed.parse(&mut store, "now", &[], outcome));
    assert_eq!(v.as_str(), Some("+"));
    assert_eq!(calls.lock().unwrap()[0], "built:exact-owner");
    // The template stays: replacement and validation go through it.
    assert!(placed.query("x", &[]).is_ok());
    placed.activate_for_validation().unwrap();
    assert_eq!(placed.placement(), Placement::Main);
    assert!(matches!(
        placed.answer(&mut store, "now", &[]).unwrap(),
        Answer::Now(_)
    ));
}

struct Rust(&'static str);

impl DataSource for Rust {
    fn app_id(&self) -> &str {
        self.0
    }

    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        Ok(Value::Number(4.0))
    }

    /// The candidate names what `receipt` says: this source's id again, the base app, or another app.
    fn replacement(&self, _: &[u8], receipt: &str, _: Vec<u8>) -> Result<Self, DataError> {
        Ok(Self(match receipt {
            "same" => self.0,
            "base" => "com.exact.test",
            _ => "com.example.other",
        }))
    }
}

#[test]
fn a_placed_source_composes_under_the_modules_resolved_id() {
    let js = Source::new("js");
    let unnamed = Placed::new(Rust(""), Placement::Main);
    assert!(Mixed::new(js.clone(), unnamed, &["js"], &["rust"]).is_err());
    let named = Placed::new(Rust(""), Placement::Main).named("com.exact.test", None);
    let mut mixed = Mixed::new(js.clone(), named, &["js"], &["rust"]).unwrap();
    assert_eq!(mixed.app_id(), "com.exact.test");
    assert_eq!(mixed.query("rust", &[]).unwrap(), Value::Number(4.0));
    let mut js = js;
    js.id = "com.exact.test.dev".into();
    let placed = |id| Placed::new(Rust(id), Placement::Main).named(&js.id, Some("com.exact.test"));
    let mixed = Mixed::new(js.clone(), placed("com.exact.test"), &["js"], &["rust"]).unwrap();
    assert_eq!(mixed.app_id(), js.id);
    // A replacement naming the base or the variant keeps the variant's id, and one naming another app its own.
    let replaced = |id, receipt| placed(id).replacement(&[], receipt, Vec::new()).unwrap();
    assert_eq!(replaced("com.exact.test", "same").app_id(), js.id);
    assert_eq!(replaced("com.exact.test.dev", "base").app_id(), js.id);
    assert_eq!(replaced("", "base").app_id(), js.id);
    assert_eq!(
        replaced("com.exact.test", "other").app_id(),
        "com.example.other"
    );
    let other = placed("com.example.other");
    assert_eq!(other.app_id(), "com.example.other");
    assert!(Mixed::new(js, other, &["js"], &["rust"]).is_err());
}

#[test]
fn mixed_ambient_taint_aggregates_both_children_and_counts_dropped_inline_ordered_turns() {
    struct Tainted(&'static str, bool, bool);
    impl DataSource for Tainted {
        fn app_id(&self) -> &str {
            "com.exact.test"
        }
        fn grants(&self) -> &str {
            "secret.keep shared\n"
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Ok(Value::Unit)
        }
        fn answer(&mut self, store: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
            store.observe_entropy();
            store.observe_clock();
            Ok(Answer::Now(Value::str(self.0)))
        }
        fn ambient_taint(&self, _: &str) -> (bool, bool) {
            (self.1, self.2)
        }
    }

    // Empty source name aggregates both children for render-wide taint checks.
    let mixed = Mixed::new(
        Tainted("js", true, false),
        Tainted("rust", false, true),
        &["js"],
        &["rust"],
    )
    .unwrap();
    assert_eq!(mixed.ambient_taint(""), (true, true));
    assert_eq!(mixed.ambient_taint("js"), (true, false));
    assert_eq!(mixed.ambient_taint("rust"), (false, true));

    // Inline child in an ordered set with a worker child: a let-go turn still counts its draws.
    let mut worker = Placed::new(Tainted("rust", false, false), Placement::Worker);
    worker.activate().unwrap();
    let mut mixed = Mixed::new(Tainted("js", false, false), worker, &["js"], &["rust"]).unwrap();
    let mut store = Store::new("secret.keep shared\n", []);
    let Answer::Later(req) = mixed
        .answer_for(exact_runner::Target::Resource(0), &mut store, "js", &[])
        .unwrap()
    else {
        panic!("ordered turn");
    };
    let outcome = run(mixed.dispatch(req.continuation.unwrap(), &store));
    // Let go before parsing the inline ordered turn's envelope.
    mixed.forgotten(&store, &[]);
    assert_eq!((store.entropy_draws(), store.clock_reads()), (1, 1));
    assert_eq!(mixed.ambient_taint(""), (true, true));
    assert_eq!(mixed.ambient_taint("js"), (true, true));
    assert_eq!(mixed.ambient_taint("rust"), (false, false));
    // A subsequent dropped_reply does not double-count.
    mixed.dropped_reply(&mut store, &outcome);
    assert_eq!((store.entropy_draws(), store.clock_reads()), (1, 1));
}

#[test]
fn a_private_app_keeps_no_worker_or_mixed_answer_that_called_native_code() {
    use exact_plan::{builder::PlanBuilder, TypeKind};
    use exact_runner::Runner;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct NativeProbe {
        ready: Arc<AtomicBool>,
        calls_native: bool,
    }
    impl DataSource for NativeProbe {
        fn app_id(&self) -> &str {
            "com.exact.test"
        }
        fn grants(&self) -> &str {
            "secret.keep shared\ndevice.health-read purpose.health\n"
        }
        fn ready(&self) -> bool {
            self.ready.load(Ordering::Acquire)
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            unreachable!("the fixture implements answer")
        }
        fn answer(&mut self, store: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
            let _ = store.get("shared");
            if self.calls_native {
                store.observe_native_call();
            }
            Ok(Answer::Now(Value::str(if self.calls_native {
                "private-native"
            } else {
                "safe-store"
            })))
        }
    }

    struct Idle;
    impl DataSource for Idle {
        fn app_id(&self) -> &str {
            "com.exact.test"
        }
        fn grants(&self) -> &str {
            "secret.keep shared\n"
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Ok(Value::Unit)
        }
    }

    enum PlacedOrMixed {
        Worker(Placed<NativeProbe>),
        Mixed(Mixed<NativeProbe, Placed<Idle>>),
    }
    impl DataSource for PlacedOrMixed {
        fn app_id(&self) -> &str {
            match self {
                Self::Worker(d) => d.app_id(),
                Self::Mixed(d) => d.app_id(),
            }
        }
        fn grants(&self) -> &str {
            match self {
                Self::Worker(d) => d.grants(),
                Self::Mixed(d) => d.grants(),
            }
        }
        fn activate(&mut self) -> Result<(), DataError> {
            match self {
                Self::Worker(d) => d.activate(),
                Self::Mixed(d) => d.activate(),
            }
        }
        fn ready(&self) -> bool {
            match self {
                Self::Worker(d) => d.ready(),
                Self::Mixed(d) => d.ready(),
            }
        }
        fn placement(&self) -> Placement {
            match self {
                Self::Worker(d) => d.placement(),
                Self::Mixed(d) => d.placement(),
            }
        }
        fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
            match self {
                Self::Worker(d) => d.query(source, args),
                Self::Mixed(d) => d.query(source, args),
            }
        }
        fn answer_for(
            &mut self,
            target: exact_runner::Target,
            store: &mut Store,
            source: &str,
            args: &[Value],
        ) -> Result<Answer, DataError> {
            match self {
                Self::Worker(d) => d.answer_for(target, store, source, args),
                Self::Mixed(d) => d.answer_for(target, store, source, args),
            }
        }
        fn parse_fetch_for(
            &mut self,
            target: exact_runner::Target,
            fetch: Option<u64>,
            store: &mut Store,
            source: &str,
            args: &[Value],
            outcome: Outcome,
        ) -> Result<Option<Answer>, DataError> {
            match self {
                Self::Worker(d) => d.parse_fetch_for(target, fetch, store, source, args, outcome),
                Self::Mixed(d) => d.parse_fetch_for(target, fetch, store, source, args, outcome),
            }
        }
        fn dispatch(&mut self, token: u64, store: &Store) -> Dispatch {
            match self {
                Self::Worker(d) => d.dispatch(token, store),
                Self::Mixed(d) => d.dispatch(token, store),
            }
        }
        fn release(&mut self, store: &Store) -> Vec<(u64, Dispatch)> {
            match self {
                Self::Worker(d) => d.release(store),
                Self::Mixed(d) => d.release(store),
            }
        }
    }

    let make_plan = || {
        let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        let text = b.primitive(TypeKind::String);
        let r = b.resource("answer", "probe", &[], text, Some(&Value::str("loading")));
        b.set_resource_initial_args(r, &[]);
        b.node(
            exact_kernel::NodeType::View as u8,
            None,
            None,
            0,
            &[],
            &[],
            None,
        );
        let mut plan = b.finish().unwrap();
        plan.resources[0].reader = true;
        plan.resources[0].keep = true;
        plan
    };

    for is_mixed in [false, true] {
        for calls_native in [true, false] {
            let ready = Arc::new(AtomicBool::new(false));
            let probe = NativeProbe {
                ready: ready.clone(),
                calls_native,
            };
            let data = if is_mixed {
                let rust = Placed::new(Idle, Placement::Worker);
                PlacedOrMixed::Mixed(Mixed::new(probe, rust, &["probe"], &["idle"]).unwrap())
            } else {
                PlacedOrMixed::Worker(Placed::new(probe, Placement::Worker))
            };
            let mut r = Runner::boot_stored(
                make_plan(),
                data,
                exact_kernel::Kernel::with_monospace(),
                Vec::new(),
                Default::default(),
                "/",
            )
            .unwrap();
            r.data().activate().unwrap();
            ready.store(true, Ordering::Release);
            r.data_ready().unwrap();
            let requests = r.take_requests();
            assert_eq!(requests.len(), 1, "is_mixed={is_mixed}");
            let outcome = run(r.dispatch_work(turn_token(&requests[0])));
            r.fulfill(requests[0].ticket, outcome).unwrap();

            let kept = r
                .store()
                .snapshot()
                .into_iter()
                .any(|(name, _)| name == format!("{}answer", Store::KEPT));
            let not_kept_logs = r
                .journal()
                .filter(|line| line.contains("not kept: resource `answer`"))
                .count();
            if calls_native {
                assert_eq!(resource(&r, "answer"), "private-native");
                assert!(
                    !kept,
                    "native call must not persist kept answer (is_mixed={is_mixed})"
                );
                assert_eq!(not_kept_logs, 1, "is_mixed={is_mixed}");
            } else {
                assert_eq!(resource(&r, "answer"), "safe-store");
                assert!(
                    kept,
                    "marked non-native answer should persist (is_mixed={is_mixed})"
                );
                assert_eq!(not_kept_logs, 0, "is_mixed={is_mixed}");
            }
        }
    }
}
