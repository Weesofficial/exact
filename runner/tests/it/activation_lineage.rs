//! LLP 1133.023 D7a's data source activation: it re-asks a resource with the lineage of that
//! resource's own ask that waited, only at the arguments it waited at, numbers by bits, and a
//! kept answer admitted before readiness waits as any ask does.

use exact_kernel::{Kernel, Offer};
use exact_plan::Value;
use exact_runner::{
    Answer, DataError, DataSource, Event, Outcome, Request, Response, Runner, Store,
};

struct KeptData {
    ready: bool,
    asked: Vec<Vec<Value>>,
}

impl DataSource for KeptData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("unexpected query {source}")
    }

    fn grants(&self) -> &str {
        "secret.keep reopen"
    }

    fn ready(&self) -> bool {
        self.ready
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        assert!(self.ready);
        match source {
            "load" => return Ok(Answer::Now(Value::Number(40.))),
            "save" => {
                self.asked.push(vec![Value::str("sent")]);
                return Ok(Answer::Now(Value::Number(40.)));
            }
            "closeOnSaved" => {
                let closed = args == [Value::Number(40.0)];
                self.asked
                    .push(vec![Value::str("guarded gate"), Value::Bool(closed)]);
                return Ok(Answer::Now(Value::Bool(closed)));
            }
            "afterGate" => {
                self.asked.push(vec![Value::str("after gate")]);
                return Ok(Answer::Now(Value::Number(1.0)));
            }
            "loadGate" | "loadGateControl" => {
                let open = store.get("reopen").is_some() || source == "loadGateControl";
                self.asked.push(vec![Value::str("gate"), Value::Bool(open)]);
                return Ok(Answer::Now(Value::Bool(!open)));
            }
            "setGate" => {
                self.asked.push(vec![Value::str("write")]);
                store.set("reopen", "yes")?;
                return Ok(Answer::Now(Value::Number(1.0)));
            }
            "loadNegative" => return Ok(Answer::Now(Value::Number(-0.0))),
            "loadPositive" => return Ok(Answer::Now(Value::Number(0.0))),
            _ => {}
        }
        assert_eq!(source, "loadKept");
        self.asked.push(args.to_vec());
        Ok(Answer::Later(Request::native(b"{}".to_vec())))
    }

    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        _: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        Ok(Answer::Now(Value::Number(30.)))
    }
}

fn press(r: &mut Runner<KeptData>, name: &str) {
    let view = r.kernel().find_by_test_id(name)[0];
    let id = r.kernel().node_by_key(view).unwrap().id;
    r.dispatch(id, Event::Press).unwrap();
}

fn deliver(r: &mut Runner<KeptData>) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400., 800.))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

#[test]
fn a_kept_readers_waiting_ask_keeps_its_own_lineage() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state opened = true
  state adjustment = 0
  action revise
    adjustment = adjustment + 1
  action close
    opened = false
  resource waiting = load("waiting") as shape number
  resource retained = loadKept("retained") CONTEXT when opened || waiting > 0 as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(waiting + retained) height=1
      button "Revise" press=revise testId="revise"
      button "Close" press=close testId="close"
"#;
    let cases = [
        ("bare boot", false, "boot", false, true),
        ("boot has context", true, "boot", false, true),
        ("marked revision", true, "marked", false, true),
        ("unmarked revision", true, "bare", false, false),
        ("closed then reopened", true, "boot", true, false),
    ];
    for (name, with_context, via, close, expected) in cases {
        let source = source.replace("CONTEXT", if with_context { "with adjustment" } else { "" });
        let mut plan = contract::compile(&source).unwrap();
        let i = plan
            .resources
            .iter()
            .position(|row| plan.str(row.name) == "retained")
            .unwrap();
        plan.resources[i].reader = true;
        let mut writer = exact_plan::bytes::Writer::default();
        Value::list(vec![Value::str("retained")]).encode(&mut writer);
        Value::Number(15.).encode(&mut writer);
        let kept = vec![(format!("{}retained", Store::KEPT), writer.into_vec())];
        let mut r = Runner::boot_stored(
            plan,
            KeptData {
                ready: false,
                asked: Vec::new(),
            },
            Kernel::with_monospace(),
            kept,
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(r.shown_resource("retained"), Some(&Value::Number(15.)));
        match via {
            "marked" => {
                r.act("revise", Vec::new()).unwrap();
            }
            "bare" => press(&mut r, "revise"),
            _ => {}
        }
        if close {
            press(&mut r, "close");
        }
        assert!(r.data().asked.is_empty());
        r.data().ready = true;
        r.data_ready().unwrap();
        let mut args = vec![Value::str("retained")];
        if with_context {
            args.push(Value::Number(if via == "boot" { 0. } else { 1. }));
        }
        assert_eq!(r.data().asked, [args], "{name}");
        let out = r.take_requests();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].target, "retained");
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(out[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        let found = deliver(&mut r);
        assert_eq!(found, expected, "{name}");
    }
}

#[test]
fn an_ask_the_activation_moves_from_0_to_minus_0_is_fresh() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource waiting = SOURCE("waiting") as shape number
  resource retained = loadKept(waiting) as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained) height=1
"#;
    fn bits(value: &Value) -> u64 {
        let Value::Number(value) = value else {
            panic!("expected number")
        };
        value.to_bits()
    }
    for (name, actual, expected) in [
        ("loadPositive", 0.0_f64, true),
        ("loadNegative", -0.0_f64, false),
    ] {
        let source = source.replace("SOURCE", name);
        let plan = contract::compile(&source).unwrap();
        let mut r = Runner::boot(
            plan,
            KeptData {
                ready: false,
                asked: Vec::new(),
            },
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(
            r.shown_resource("waiting").map(bits),
            Some(0.0_f64.to_bits())
        );
        assert!(r.data().asked.is_empty());
        r.data().ready = true;
        r.data_ready().unwrap();
        assert_eq!(bits(&r.data().asked[0][0]), actual.to_bits());
        let out = r.take_requests();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].target, "retained");
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(out[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        let found = deliver(&mut r);
        assert_eq!(found, expected, "{name}");
    }
}

#[test]
fn a_wait_moved_from_0_to_minus_0_before_readiness_takes_the_new_lineage() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state opened = false
  state arg = 0
  action open
    opened = true
  action pick(n: number)
    arg = n
    refresh retained
  resource retained = loadKept(arg) when opened as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained) height=1
      button "Open" press=open testId="open"
"#;
    let mut observed = Vec::new();
    for n in [0.0_f64, -0.0_f64, 1.0_f64] {
        let plan = contract::compile(source).unwrap();
        let mut r = Runner::boot(
            plan,
            KeptData {
                ready: false,
                asked: Vec::new(),
            },
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        press(&mut r, "open");
        r.act("pick", vec![Value::Number(n)]).unwrap();
        assert!(r.data().asked.is_empty());
        r.data().ready = true;
        r.data_ready().unwrap();
        let Value::Number(argument) = r.data().asked[0][0] else {
            panic!("expected number")
        };
        assert_eq!(argument.to_bits(), n.to_bits());
        let out = r.take_requests();
        assert_eq!(out.len(), 1);
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(out[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        let found = deliver(&mut r);
        observed.push(found);
    }
    assert_eq!(observed, [false, true, true]);
}

#[test]
fn a_contextual_checkpoint_stand_in_keeps_lineage_through_refusal_recovery() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state context = 7
  resource retained = loadKept("retained") with context as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  mutation saved as shape number
  derive guard = 1 / (match saved { case some(n) => n - 40, case none => 1 })
  action submit
    send saved = save()
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + guard) height=1
"#;
    let args = vec![Value::str("retained"), Value::Number(7.)];
    let checkpoint = exact_runner::Checkpoint {
        location: "/".to_owned(),
        answers: vec![(
            "retained".to_owned(),
            "loadKept".to_owned(),
            args.clone(),
            Value::Number(15.),
        )],
        open: vec![0],
        ..Default::default()
    };
    for refuses in [false, true] {
        let mut r = Runner::boot_checkpoint(
            contract::compile(source).unwrap(),
            KeptData {
                ready: false,
                asked: Vec::new(),
            },
            Kernel::with_monospace(),
            &checkpoint,
            Vec::new(),
            Default::default(),
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(r.shown_resource("retained"), Some(&Value::Number(15.)));
        if refuses {
            r.act("submit", Vec::new()).unwrap();
        }
        assert!(r.data().asked.is_empty());
        r.data().ready = true;
        r.data_ready()
            .unwrap()
            .expect("standing activation or recovery");
        assert_eq!(
            r.data()
                .asked
                .iter()
                .any(|v| v == &vec![Value::str("sent")]),
            refuses
        );
        if refuses {
            assert!(
                r.journal().any(|line| line.contains("refused")),
                "primary activation refused"
            );
        }
        assert_eq!(
            r.data().asked.last(),
            Some(&args),
            "full checkpoint arguments"
        );
        let out = r.take_requests();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].target, "retained");
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(out[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        assert!(
            deliver(&mut r),
            "the waiting checkpoint ask should retain lineage; refuses={refuses}"
        );
    }
}

#[test]
fn cancelling_a_wait_cannot_restore_its_older_traced_ask() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state key = "old"
  action choose
    key = "new"
  resource closed = GATE() as shape bool
  resource retained = loadKept(key) when !closed as shape number
  resource reopen = setGate(retained) as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + reopen) height=1
      button "Choose" press=choose testId="choose"
"#;
    let mut results = Vec::new();
    for close in [false, true] {
        let source = source.replace("GATE", if close { "loadGate" } else { "loadGateControl" });
        let mut plan = contract::compile(&source).unwrap();
        let index = plan
            .resources
            .iter()
            .position(|row| plan.str(row.name) == "retained")
            .unwrap();
        plan.resources[index].reader = true;
        let mut writer = exact_plan::bytes::Writer::default();
        Value::list(vec![Value::str("old")]).encode(&mut writer);
        Value::Number(15.).encode(&mut writer);
        let kept = vec![(format!("{}retained", Store::KEPT), writer.into_vec())];
        let mut r = Runner::boot_stored(
            plan,
            KeptData {
                ready: false,
                asked: Vec::new(),
            },
            Kernel::with_monospace(),
            kept,
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(r.shown_resource("retained"), Some(&Value::Number(15.)));
        press(&mut r, "choose");
        assert!(r.data().asked.is_empty());
        r.data().ready = true;
        r.data_ready().unwrap().expect("activation settles");
        let asked = &r.data().asked;
        assert_eq!(
            asked.first(),
            Some(&vec![Value::str("gate"), Value::Bool(!close)])
        );
        if close {
            assert_eq!(asked.get(1), Some(&vec![Value::str("write")]));
            assert_eq!(
                asked.get(2),
                Some(&vec![Value::str("gate"), Value::Bool(true)])
            );
            assert_eq!(asked.get(3), Some(&vec![Value::str("new")]));
        }
        let out = r.take_requests();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].target, "retained");
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(out[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        results.push(deliver(&mut r));
    }
    assert_eq!(results, [false, false]);
}

#[test]
fn refusal_after_a_gate_closes_restores_the_waiting_checkpoint_ask() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state context = 7
  mutation saved as shape number
  resource closed = closeOnSaved(match saved { case some(n) => n, case none => 0 }) as shape bool
  resource retained = loadKept("retained") with context when !closed as shape number
  resource afterGate = afterGate(retained) as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  derive guard = 1 / (match saved { case some(n) => n - 40 + afterGate - 1, case none => 1 })
  action submit
    send saved = save()
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + guard) height=1
"#;
    let args = vec![Value::str("retained"), Value::Number(7.)];
    let checkpoint = exact_runner::Checkpoint {
        location: "/".to_owned(),
        answers: vec![(
            "retained".to_owned(),
            "loadKept".to_owned(),
            args.clone(),
            Value::Number(15.),
        )],
        open: vec![0],
        ..Default::default()
    };
    let mut r = Runner::boot_checkpoint(
        contract::compile(source).unwrap(),
        KeptData {
            ready: false,
            asked: Vec::new(),
        },
        Kernel::with_monospace(),
        &checkpoint,
        Vec::new(),
        Default::default(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.shown_resource("retained"), Some(&Value::Number(15.)));
    r.act("submit", Vec::new()).unwrap();
    assert!(r.data().asked.is_empty());
    r.data().ready = true;
    r.data_ready().unwrap().expect("standing recovery");
    let asked = &r.data().asked;
    assert_eq!(asked[0], [Value::str("sent")]);
    assert_eq!(asked[1], [Value::str("guarded gate"), Value::Bool(true)]);
    assert_eq!(asked[2], [Value::str("after gate")]);
    assert_eq!(asked[3], [Value::str("guarded gate"), Value::Bool(false)]);
    assert_eq!(asked[4], args);
    assert!(r.journal().any(|line| line.contains("refused")));
    let out = r.take_requests();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].target, "retained");
    r.mark_inputs(true);
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    let reply = Outcome::Response(Response {
        status: 200,
        headers: Vec::new(),
        body: b"30".to_vec(),
    });
    assert!(
        r.fulfill(out[0].ticket, reply)
            .unwrap()
            .unwrap()
            .layout_invalidated
    );
    assert!(
        deliver(&mut r),
        "refusal restored the original wait, including its lineage"
    );
}
