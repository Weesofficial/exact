//! LLP 1133.023 D7a for an upload kept in flight: at the very same arguments it keeps its own
//! lineage; a context the data source's activation changes is that activation's own work.

use exact_kernel::{Kernel, Offer};
use exact_plan::Value;
use exact_runner::{
    Answer, DataError, DataSource, Event, Outcome, Request, Response, Runner, Store,
};

struct Data {
    ready: bool,
    activating: bool,
    retargets: bool,
    negative: bool,
    armed_at: Vec<Value>,
    reply_args: Vec<Value>,
    checked_contexts: Vec<Value>,
}

impl DataSource for Data {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        unreachable!()
    }
    fn ready(&self) -> bool {
        self.ready
    }
    fn answer(&mut self, _: &mut Store, source: &str, args: &[Value]) -> Result<Answer, DataError> {
        assert!(self.ready);
        Ok(match source {
            "load" if !self.activating => Answer::Later(Request::get("https://example.test/load")),
            "load" if self.negative => Answer::Now(Value::Number(-0.)),
            "load" => Answer::Now(Value::Number(if self.retargets { 40. } else { 0. })),
            "save" => Answer::Now(Value::Number(40.)),
            "sentinel" => {
                self.checked_contexts.push(args[1].clone());
                Answer::Now(Value::Number(1.))
            }
            "upload" => {
                assert!(self.armed_at.is_empty());
                self.armed_at = args.to_vec();
                Answer::stream(
                    Request::post_json("https://example.test/upload", "{}").upload_progress(),
                )
            }
            _ => panic!("{source}"),
        })
    }
    fn parse(
        &mut self,
        _: &mut Store,
        name: &str,
        args: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        assert_eq!(name, "upload");
        self.reply_args = args.to_vec();
        Ok(Answer::Now(Value::Number(30.)))
    }
}

#[test]
fn an_uploads_new_activation_context_cannot_borrow_the_old_tickets_lineage() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  state armed = false
  action arm
    armed = true
  action sampleGeometry
    refresh g
  resource waiting = load("waiting") as shape number
  mutation saved as shape number
  action submit
    send saved = save()
  derive context = match saved { case some(n) => n, case none => waiting }
  resource progress = upload("asset") with context when armed as shape number
  resource checked = sentinel(progress, context) as shape number
  derive guard = 1 / (match saved { case some(n) => n - 40 + checked - 1, case none => 1 })
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(progress + guard) height=1
      button "Arm" press=arm testId="arm"
"#;
    let mut results = Vec::new();
    // A context moved from 0 to -0 is moved: arguments compare by their bits.
    for (retargets, refuses, finish_before_delivery, negative) in [
        (false, false, false, false),
        (true, true, false, false),
        (false, false, true, false),
        (true, false, false, false),
        (false, false, false, true),
    ] {
        let standing_retarget = retargets && !refuses;
        let plan = contract::compile(source).unwrap();
        let mut r = Runner::boot(
            plan,
            Data {
                ready: false,
                activating: false,
                retargets: standing_retarget,
                negative,
                armed_at: Vec::new(),
                reply_args: Vec::new(),
                checked_contexts: Vec::new(),
            },
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        if refuses {
            r.act("submit", Vec::new()).unwrap();
        }
        assert!(r.take_requests().is_empty());
        r.data().ready = true;
        r.act("sampleGeometry", Vec::new()).unwrap();
        r.take_requests();
        let deliver = |r: &mut Runner<Data>| {
            let root = r.roots()[0];
            r.kernel_mut()
                .compute_layout(root, Offer::definite(400., 800.))
                .unwrap();
            r.refresh_geometry().unwrap().is_some()
        };
        r.mark_inputs(true);
        if !finish_before_delivery {
            assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        }
        let key = r.kernel().find_by_test_id("arm")[0];
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, Event::Press.acted(true)).unwrap();
        let upload = r
            .take_requests()
            .into_iter()
            .find(|o| o.target == "progress")
            .expect("upload handoff");
        assert_eq!(r.data().armed_at, [Value::str("asset"), Value::Number(0.)]);
        if finish_before_delivery {
            let (root, now) = (r.roots()[0], r.now_ms());
            let ended = r.dispatch_at(root, Event::ActEnd, now);
            assert!(ended.error.is_none() && ended.receipts.is_empty());
            assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        }
        r.data().activating = true;
        r.data_ready().unwrap().unwrap();
        if refuses {
            assert!(
                r.journal().any(|line| line.contains("refused")),
                "primary refused"
            );
            assert!(
                r.data().checked_contexts.contains(&Value::Number(40.)),
                "primary reached and checked the retargeted context before refusing"
            );
            assert_eq!(r.data().checked_contexts.last(), Some(&Value::Number(0.)));
        }
        assert_eq!(
            r.resource("waiting"),
            Some(&Value::Number(if standing_retarget { 40. } else { 0. }))
        );
        assert!(!r.take_requests().iter().any(|o| o.target == "progress"));
        assert!(r.pending().iter().any(|(_, t)| *t == upload.ticket));
        let reply = Outcome::Response(Response {
            status: 200,
            headers: Vec::new(),
            body: b"30".to_vec(),
        });
        assert!(
            r.fulfill(upload.ticket, reply)
                .unwrap()
                .unwrap()
                .layout_invalidated
        );
        assert_eq!(
            r.data().reply_args,
            [
                Value::str("asset"),
                Value::Number(if standing_retarget { 40. } else { 0. })
            ]
        );
        let actual = deliver(&mut r);
        results.push(actual);
    }
    assert_eq!(results, [true, true, true, false, false]);
}
