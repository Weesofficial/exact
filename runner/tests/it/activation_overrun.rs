//! LLP 1133.023 D7a for a held overrun re-ask in the data source's activation: the original
//! wait keeps its lineage until it is handed off, and a later ask of that resource is the
//! activation's own work.

use exact_kernel::{Kernel, Offer};
use exact_plan::Value;
use exact_runner::{Answer, DataError, DataSource, Runner, Store};

struct Data {
    ready: bool,
    writes: bool,
    allowed: bool,
    calls: Vec<&'static str>,
}

impl DataSource for Data {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        unreachable!()
    }
    fn ready(&self) -> bool {
        self.ready
    }
    fn grants(&self) -> &str {
        "secret.keep closed"
    }
    fn answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        assert!(self.ready);
        Ok(match source {
            "loadSwitch" => {
                self.calls.push("mount writer");
                Answer::Now(Value::Number(40.))
            }
            "loadHeld" => {
                assert_eq!(args, [Value::str("same")]);
                let phase = if store.get("closed").is_some() {
                    "new"
                } else {
                    "old"
                };
                self.calls.push(phase);
                if !self.allowed {
                    return Err(DataError::Overrun("turn budget".into()));
                }
                Answer::Now(Value::Number(30.))
            }
            "writeGate" => {
                self.calls.push("writer");
                if self.writes {
                    store.set("closed", "yes")?;
                }
                Answer::Now(Value::Number(0.))
            }
            _ => panic!("{source}"),
        })
    }
}

#[test]
fn an_overrun_handoff_keeps_the_original_wait_and_drops_lineage_after_new_work() {
    let source = r#"shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  frame: option<Rect>
component App
  resource mount = loadSwitch() as shape number
  resource retained = loadHeld("same") as shape number
  resource g = exactGeometry("hero") as shape Hero
  derive last = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id="hero" width=(last + 1) height=40
      column width=(retained + 1) height=1
      if mount > 0
        Writer()
component Writer
  resource marker = writeGate() as shape number
  view
    column width=(marker + 1) height=1
"#;
    for writes in [false, true] {
        let plan = contract::compile(source).unwrap();
        let mut r = Runner::boot(
            plan,
            Data {
                ready: false,
                writes,
                allowed: false,
                calls: Vec::new(),
            },
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        assert!(r.take_requests().is_empty());
        r.data().ready = true;
        r.data_ready().unwrap().unwrap();
        let calls = r.data().calls.clone();
        let expected: &[&str] = if writes {
            &["mount writer", "old", "writer", "new"]
        } else {
            &["mount writer", "old", "writer"]
        };
        assert_eq!(calls, expected);
        let pending = r.pending();
        assert_eq!(pending.len(), 1);
        assert!(r.is_reask_wait(pending[0].1));
        assert_eq!(pending[0].1, 1, "the same held ticket is retained");
        assert!(r.take_requests().is_empty());
        let deliver = |r: &mut Runner<Data>| {
            let root = r.roots()[0];
            r.kernel_mut()
                .compute_layout(root, Offer::definite(400., 800.))
                .unwrap();
            r.refresh_geometry().unwrap().is_some()
        };
        r.mark_inputs(true);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
        r.data().allowed = true;
        let due = r.reask_due_ms().expect("held wait");
        let landed = r.advance(due).unwrap();
        assert!(landed.iter().any(|r| r.layout_invalidated));
        assert_eq!(r.resource("retained"), Some(&Value::Number(30.)));
        assert_eq!(
            deliver(&mut r),
            !writes,
            "writer changed the store={writes}"
        );
    }
}
