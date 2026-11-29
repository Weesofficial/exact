//! LLP 1133.023 D7a's data source activation: once the ask that waited is handed off, every
//! request of it enqueued under its own cause, a later ask of that resource within the
//! activation is the activation's own work.

use exact_kernel::{Kernel, Offer};
use exact_plan::Value;
use exact_runner::{
    Answer, DataError, DataSource, Outcome, Request, Response, Runner, Store, Target,
};

struct Data {
    ready: bool,
    retarget: bool,
    staged: Vec<(bool, Vec<Value>)>,
    extra: Option<Request>,
}

impl DataSource for Data {
    fn ready(&self) -> bool {
        self.ready
    }
    fn grants(&self) -> &str {
        "secret.keep updated"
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
        assert!(self.ready);
        let updated = store.get("updated").is_some();
        Ok(match source {
            "readRevision" => Answer::Now(Value::Number(if updated && self.retarget {
                1.
            } else {
                0.
            })),
            "wakeWriter" => Answer::Now(Value::Bool(true)),
            "noWriter" => Answer::Now(Value::Bool(false)),
            "requestPair" => {
                self.staged.push((updated, args.to_vec()));
                let serial = self.staged.len();
                self.extra = Some(Request::get(&format!("https://example.test/{serial}/b")));
                Answer::Later(Request::get(&format!("https://example.test/{serial}/a")))
            }
            "writeMarker" => {
                if !updated {
                    store.set("updated", "true")?;
                }
                Answer::Now(Value::Number(1.))
            }
            _ => panic!("unexpected answer {source}"),
        })
    }

    fn more_for(&mut self, _: Target) -> Vec<Request> {
        self.extra.take().into_iter().collect()
    }

    fn parse(
        &mut self,
        _: &mut Store,
        source: &str,
        _: &[Value],
        _: Outcome,
    ) -> Result<Answer, DataError> {
        assert_eq!(source, "requestPair");
        Ok(Answer::Now(Value::Number(30.)))
    }
}

fn deliver(r: &mut Runner<Data>) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400.0, 800.0))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

#[test]
fn all_published_tickets_follow_the_staged_ask_replacing_the_first_pair() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource revision = readRevision() as shape number
  resource retained = requestPair(revision) as shape number
  resource marker = writeMarker(retained) as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + marker) height=1
"#;
    for retarget in [false, true] {
        for reply_index in [0, 1] {
            let mut r = Runner::boot(
                contract::compile(source).unwrap(),
                Data {
                    ready: false,
                    retarget,
                    staged: Vec::new(),
                    extra: None,
                },
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
            .unwrap();
            assert!(r.take_requests().is_empty());
            r.data().ready = true;
            assert!(r.data_ready().unwrap().is_some());
            assert_eq!(
                r.data().staged,
                [
                    (false, vec![Value::Number(0.)]),
                    (true, vec![Value::Number(if retarget { 1. } else { 0. })]),
                ],
            );
            let outgoing = r.take_requests();
            assert_eq!(outgoing.len(), 2);
            assert_eq!(outgoing[0].request.url, "https://example.test/2/a");
            assert_eq!(outgoing[1].request.url, "https://example.test/2/b");
            r.mark_inputs(true);
            assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
            let reply = Outcome::Response(Response {
                status: 200,
                headers: Vec::new(),
                body: b"30".to_vec(),
            });
            assert!(
                r.fulfill(outgoing[reply_index].ticket, reply)
                    .unwrap()
                    .unwrap()
                    .layout_invalidated
            );
            assert_eq!(
                deliver(&mut r),
                !retarget,
                "retarget={retarget}, reply_index={reply_index}"
            );
        }
    }
}

#[test]
fn a_pair_already_enqueued_before_a_mount_write_cannot_trace_its_replacement() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource retained = requestPair(0) as shape number
  resource mounted = MOUNT() as shape bool
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained) height=1
      if mounted
        Writer()

component Writer
  resource marker = writeMarker(0) as shape number
  view
    column width=(marker) height=1
"#;
    for mounts in [false, true] {
        for reply_index in [0, 1] {
            let mount_source = if mounts { "wakeWriter" } else { "noWriter" };
            let mut r = Runner::boot(
                contract::compile(&source.replace("MOUNT", mount_source)).unwrap(),
                Data {
                    ready: false,
                    retarget: false,
                    staged: Vec::new(),
                    extra: None,
                },
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
            .unwrap();
            assert!(r.take_requests().is_empty());
            r.data().ready = true;
            assert!(r.data_ready().unwrap().is_some());
            let stages = r.data().staged.clone();
            let outgoing = r.take_requests();
            let alive = r.pending();
            let urls: Vec<_> = outgoing.iter().map(|o| o.request.url.as_str()).collect();
            let pending: Vec<_> = alive.iter().map(|(_, id)| *id).collect();
            let resolve = |r: &mut Runner<Data>, ticket| {
                let reply = Outcome::Response(Response {
                    status: 200,
                    headers: Vec::new(),
                    body: b"30".to_vec(),
                });
                r.fulfill(ticket, reply).unwrap()
            };
            if mounts {
                assert_eq!(
                    stages,
                    [
                        (false, vec![Value::Number(0.)]),
                        (true, vec![Value::Number(0.)])
                    ]
                );
                assert_eq!(
                    urls,
                    [
                        "https://example.test/1/a",
                        "https://example.test/1/b",
                        "https://example.test/2/a",
                        "https://example.test/2/b"
                    ]
                );
                assert_eq!(pending, [outgoing[2].ticket, outgoing[3].ticket]);
                assert!(resolve(&mut r, outgoing[0].ticket).is_none());
                assert!(resolve(&mut r, outgoing[1].ticket).is_none());
            } else {
                assert_eq!(stages, [(false, vec![Value::Number(0.)])]);
                assert_eq!(
                    urls,
                    ["https://example.test/1/a", "https://example.test/1/b"]
                );
            }
            r.mark_inputs(true);
            assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
            let index = if mounts { reply_index + 2 } else { reply_index };
            assert!(
                resolve(&mut r, outgoing[index].ticket)
                    .unwrap()
                    .layout_invalidated
            );
            assert_eq!(
                deliver(&mut r),
                !mounts,
                "mounts={mounts}, reply_index={reply_index}"
            );
        }
    }
}
