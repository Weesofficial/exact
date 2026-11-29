//! LLP 1133.023 D7a's data source activation: a synchronous answer ends the ask that waited, so
//! a later ask of that resource within the activation is the activation's own work, and a
//! refused activation keeps the wait.

use exact_kernel::{Kernel, Offer};
use exact_plan::Value;
use exact_runner::{Answer, DataError, DataSource, Outcome, Request, Response, Runner, Store};

struct Data {
    ready: bool,
    calls: Vec<(String, Vec<Value>)>,
}

impl DataSource for Data {
    fn ready(&self) -> bool {
        self.ready
    }

    fn grants(&self) -> &str {
        "secret.keep updated\nsecret.keep sync"
    }

    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("unexpected query {source}")
    }

    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        assert!(self.ready, "source never runs before readiness");
        self.calls.push((source.to_owned(), args.to_vec()));
        Ok(match source {
            "load" if store.get("updated").is_none() => Answer::Now(Value::Number(15.)),
            "loadOnSync" if store.get("sync").is_some() => Answer::Now(Value::Number(15.)),
            "load" | "loadLater" | "loadOnSync" => Answer::Later(Request::native(b"{}".to_vec())),
            "save" => {
                store.set("sync", "yes")?;
                Answer::Now(Value::Number(40.))
            }
            "write" => {
                if store.get("updated").is_none() {
                    assert_eq!(args, &[Value::Number(15.)]);
                    store.set("updated", "yes")?;
                }
                Answer::Now(Value::Number(1.))
            }
            "noop" => Answer::Now(Value::Number(1.)),
            _ => panic!("unexpected answer {source}"),
        })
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

fn deliver(r: &mut Runner<Data>) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400., 800.))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

#[test]
fn a_wait_that_already_answered_cannot_trace_a_second_same_argument_ask() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource retained = READER("same") as shape number
  resource marker = WRITER(retained) as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + marker) height=1
"#;
    for (reader, writer, expected) in [("loadLater", "noop", true), ("load", "write", false)] {
        let source = source.replace("READER", reader).replace("WRITER", writer);
        let mut r = Runner::boot(
            contract::compile(&source).unwrap(),
            Data {
                ready: false,
                calls: Vec::new(),
            },
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        assert!(r.take_requests().is_empty());
        r.data().ready = true;
        assert!(r.data_ready().unwrap().is_some());
        let calls = r.data().calls.clone();
        if writer == "write" {
            let expected_calls = [
                ("load".to_owned(), vec![Value::str("same")]),
                ("write".to_owned(), vec![Value::Number(15.)]),
                ("load".to_owned(), vec![Value::str("same")]),
            ];
            assert_eq!(calls, expected_calls);
        } else {
            assert_eq!(
                calls.iter().filter(|(source, _)| source == reader).count(),
                1
            );
        }
        let outgoing = r.take_requests();
        assert_eq!(outgoing.len(), 1, "{calls:?}");
        assert_eq!(outgoing[0].target, "retained");
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(outgoing[0].ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        assert_eq!(
            deliver(&mut r),
            expected,
            "reader={reader}, writer={writer}"
        );
    }
}

#[test]
fn a_synchronous_answer_in_a_refused_primary_does_not_consume_the_wait() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource retained = loadOnSync("same") as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  mutation saved as shape number
  derive guard = 1 / (match saved { case some(n) => n - 40 + retained - 15, case none => 1 })
  action submit
    send saved = save()
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + guard) height=1
"#;
    let mut r = Runner::boot(
        contract::compile(source).unwrap(),
        Data {
            ready: false,
            calls: Vec::new(),
        },
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.act("submit", vec![]).unwrap();
    assert!(r.data().calls.is_empty());
    r.data().ready = true;
    assert!(r.data_ready().unwrap().is_some());
    assert!(r.journal().any(|line| line.contains("refused")));
    assert_eq!(
        r.data().calls,
        [
            ("save".to_owned(), vec![]),
            ("loadOnSync".to_owned(), vec![Value::str("same")]),
            ("loadOnSync".to_owned(), vec![Value::str("same")]),
        ],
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
        "the recovery retained the original wait's lineage"
    );
}
