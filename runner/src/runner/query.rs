//! Asking one resource of its source: the runner's own sources, then the
//! data seam (LLP 1030 D7, LLP 1039 D1, LLP 1038 D5).

use super::{lines, DataError, DataSource, Runner, RunnerError};
use crate::request::Answer;
use exact_plan::Value;

/// Every executor must be able to carry an argument (LLP 1027 D2).
pub(super) fn check_arguments(name: &str, args: &[Value]) -> Result<(), RunnerError> {
    fn finite(value: &Value) -> bool {
        match value {
            Value::Number(n) => n.is_finite(),
            Value::Option(Some(value)) => finite(value),
            Value::List(items) | Value::Record(items) => items.iter().all(finite),
            _ => true,
        }
    }
    if let Some(i) = args.iter().position(|arg| !finite(arg)) {
        return Err(RunnerError::Data {
            resource: name.to_string(),
            error: DataError::BadArguments(format!(
                "argument {} contains a non-finite number",
                i + 1
            )),
        });
    }
    Ok(())
}

/// Asks of one resource made by answers' commits, each with arguments unlike
/// the last, within a second, that say an argument moves on every answer.
const CHURN_ASKS: u32 = 50;

/// What a development build counts to say once that a resource is asked
/// without end: an argument that reads a clock in a derive (`performanceNow()`)
/// changes with every commit, so each answer's commit asks again.
#[derive(Default)]
pub(super) struct Churn {
    /// An answer's commit is running: only its asks count, so a person or a
    /// drive typing into a search field is not churn, under a frozen clock too.
    pub(super) answering: bool,
    /// Per resource: the arguments last asked, when its second began, the
    /// asks in it with new arguments, and whether it was said.
    rows: std::collections::HashMap<usize, (Vec<Value>, f64, u32, bool)>,
}

impl<D: DataSource> Runner<D> {
    /// Invalid options deferred until launch, once per resource and explanation.
    pub fn bake_warnings(&self) -> &[String] {
        &self.bake_warnings
    }

    pub(super) fn check_send_arguments(&self, m: usize, args: &[Value]) -> Result<(), RunnerError> {
        check_arguments(self.mutation_name(m), args)
    }

    /// [`Self::query`] under the cause resource `i` is asked with (LLP
    /// 1133.023 D7a), which its device's re-asks reuse.
    pub(super) fn query_caused(&mut self, i: usize, args: &[Value]) -> Result<Answer, RunnerError> {
        let cause = self.cause_for(super::Target::Resource(i));
        self.as_cause(cause, |r| r.query(i, args))
    }

    pub(super) fn query(&mut self, i: usize, args: &[Value]) -> Result<Answer, RunnerError> {
        self.resources[i].render_urls.clear();
        let row = self.resource_row(i);
        let source = self.plan.str(row.source).to_string();
        let resource = self.plan.str(row.name).to_string();
        check_arguments(&resource, args)?;
        if let Some(answer) = self
            .seams
            .source_answer
            .and_then(|f| f(&mut self.data, &source, args))
        {
            self.log(lines::query(&resource, &source));
            self.count_ask(i);
            return answer
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        // Delivery is the runner's own (LLP 1030 D7): the data seam never
        // sees it, and a data crate could not answer it if it did.
        if source == "exactActivities" {
            return self
                .activities_answer(i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if source == crate::delivery::SOURCE {
            return self
                .delivery_answer(i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        // @ref LLP 1123 D6 — the geometry facts, answered from the layout committed.
        if crate::native_geometry::is_geometry(&source) {
            return self
                .geometry_answer(i, args)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        // @ref LLP 1039 D1 — host facts never reach the app data source.
        if source == crate::viewport::SOURCE {
            return self
                .viewport_answer(i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if source == crate::time::SOURCE {
            return self
                .time_answer(i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if source == crate::page::SOURCE {
            return self
                .page_answer(i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if source == crate::transport::SOURCE {
            return self
                .seams
                .audio
                .transport_answer(self, i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if source == crate::midi::SOURCE {
            return self
                .seams
                .audio
                .midi_answer(self, i)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        if matches!(
            source.as_str(),
            crate::surface_record::SOURCE | crate::canvas_performance::SOURCE
        ) {
            let answer = self.links.surface_answer.ok_or_else(|| RunnerError::Data {
                resource: resource.clone(),
                error: DataError::Unavailable("this host links no surfaces".into()),
            })?;
            let row = self.resource_row(i);
            let records = if source == crate::canvas_performance::SOURCE {
                crate::canvas_performance::validate(&self.plan, row.ty).map_err(|error| {
                    RunnerError::Data {
                        resource: resource.clone(),
                        error: DataError::Unavailable(error),
                    }
                })?;
                &self.canvas_performance
            } else {
                &self.surface_records
            };
            return answer(&self.plan, records, row)
                .map(Answer::Now)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        // Driver source fault or scripted answer (`fail source`, `answer source`, #2294, #2322):
        // intercepts non-reserved resources before module, declared-fetch, or app data dispatch.
        if let Some(outcome) = self.faults.take_source(&source) {
            self.log(lines::query(&resource, &source));
            self.count_ask(i);
            self.take_fault_logs();
            return match outcome {
                super::faults::SourceFault::Fail(message) => Err(RunnerError::Data {
                    resource,
                    error: DataError::Failed(
                        crate::failure::FailureCode::Error,
                        message,
                        String::new(),
                    ),
                }),
                super::faults::SourceFault::Answer(json) => {
                    let ty = self.resource_row(i).ty;
                    crate::entry::decode_source_answer(&self.plan, ty, &json)
                        .map(Answer::Now)
                        .map_err(|e| RunnerError::Data {
                            resource,
                            error: DataError::Interface(format!("answer source {source}: {e}")),
                        })
                }
            };
        }
        // A native module's source is the module's, never the app data's
        // (LLP 1133.002 D13).
        if self.plan.module_named(&source).is_some() {
            return self.module_answer(i, &source, args);
        }
        // A source declared in Contract is the runner's to ask (LLP 1162.001).
        if self.plan.fetch_named(&source).is_some() {
            self.log(lines::query(&resource, &source));
            self.count_ask(i);
            return self
                .fetch_answer(&source, args)
                .map_err(|error| RunnerError::Data { resource, error });
        }
        // @ref LLP 1038 D5 / §8 — distinguish asked sources from compiled boot values.
        self.log(lines::query(&resource, &source));
        self.count_ask(i);
        if self.live.admitted {
            self.count_churn(i, args, &resource);
        }
        self.snapshot_sockets();
        self.sync_store_clock();
        let answer =
            self.data
                .answer_for(super::Target::Resource(i), &mut self.store, &source, args);
        let answer = self.refuse_locked(answer);
        // What its turn sent on its module's sockets (LLP 1016.000 D7, the
        // amendment of 2026-10-18), whatever it answered.
        self.stage_answer(super::Target::Resource(i));
        self.take_data_logs();
        answer.map_err(|error| RunnerError::Data { resource, error })
    }

    /// Say once, in a development build, that resource `i` is asked again
    /// and again, its arguments new each time: [`CHURN_ASKS`] in a second.
    /// An alert, so it reaches the platform's log (LLP 1146 D4).
    fn count_churn(&mut self, i: usize, args: &[Value], resource: &str) {
        let (now, answering) = (self.now_ms, self.churn.answering);
        let row = self
            .churn
            .rows
            .entry(i)
            .or_insert_with(|| (args.to_vec(), now, 0, false));
        let Some(k) = row
            .0
            .iter()
            .zip(args)
            .position(|(a, b)| a != b)
            .or((row.0.len() != args.len()).then_some(row.0.len().min(args.len())))
        else {
            return;
        };
        row.0 = args.to_vec();
        if !answering {
            return;
        }
        if now - row.1 > 1000.0 {
            row.1 = now;
            row.2 = 0;
        }
        row.2 += 1;
        if row.2 < CHURN_ASKS || std::mem::replace(&mut row.3, true) {
            return;
        }
        self.alert(format!(
            "`{resource}` was asked {CHURN_ASKS} times in a second, its arguments new each time (argument {} last): an argument that moves on every answer, such as a clock read in a derive (`performanceNow()`), asks again without end. Give it a value that changes only when the answer should, such as a timer's tick",
            k + 1
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::CHURN_ASKS;
    use crate::{Answer, Store};
    use exact_kernel::{Kernel, NodeType};
    use exact_plan::{builder::PlanBuilder, TypeKind, Value};

    struct Later;
    impl DataSource for Later {
        fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::Unavailable(source.into()))
        }
        fn answer(&mut self, _: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
            Ok(Answer::Now(Value::str("answer")))
        }
    }

    /// `r = src(<a number>)`, asked by hand with the arguments a moving
    /// clock would give it.
    fn runner() -> Runner<Later> {
        let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        let string = b.primitive(TypeKind::String);
        let arg = b.constant(&Value::Number(0.));
        let r = b.resource("r", "src", &[arg], string, Some(&Value::str("loading")));
        b.set_resource_initial_args(r, &[Value::Number(0.)]);
        b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
        let plan = b.finish().unwrap();
        Runner::boot_stored(
            plan,
            Later,
            Kernel::with_monospace(),
            Vec::new(),
            Default::default(),
            "/",
        )
        .unwrap()
    }

    #[test]
    fn journal_echo_starts_over_with_a_replacement_runner() {
        let mut r = runner();
        r.log("old runner");
        assert_eq!(
            r.journal_echo().collect::<Vec<_>>(),
            r.journal().collect::<Vec<_>>()
        );
        assert_eq!(r.journal_echo().count(), 0);
        r.log("old runner's next line");
        assert_eq!(
            r.journal_echo().collect::<Vec<_>>(),
            ["t=0 old runner's next line"]
        );
        assert_eq!(r.journal_echo().count(), 0);

        r = runner();
        let boot = r.journal().map(str::to_owned).collect::<Vec<_>>();
        assert!(!boot.is_empty());
        assert_eq!(r.journal_echo().collect::<Vec<_>>(), boot);
        assert_eq!(r.journal_echo().count(), 0);
        r.log("replacement's next line");
        assert_eq!(
            r.journal_echo().collect::<Vec<_>>(),
            ["t=0 replacement's next line"]
        );
        assert_eq!(r.journal_echo().count(), 0);
    }

    #[test]
    fn journal_echo_skips_lines_dropped_between_reads() {
        let mut r = runner();
        r.journal_echo().for_each(drop);
        for n in 0..(JOURNAL_RING + 3) {
            r.log(format!("line {n}"));
        }
        assert!(r.journal_start() > 0);
        let retained = r.journal().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(retained.len(), JOURNAL_RING);
        assert_eq!(retained.first().unwrap(), "t=0 line 3");
        assert_eq!(r.journal_echo().collect::<Vec<_>>(), retained);
        assert_eq!(r.journal_echo().count(), 0);
        r.log("after wrap");
        assert_eq!(r.journal_echo().collect::<Vec<_>>(), ["t=0 after wrap"]);
        assert_eq!(r.journal_echo().count(), 0);
    }

    /// A source whose storage is not ready yet: `answer` refuses with its
    /// error, or (with none) hands the host a continuation to finish once it is.
    struct NotReady(Option<DataError>);
    impl DataSource for NotReady {
        fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::Unavailable(source.into()))
        }
        fn answer(&mut self, _: &mut Store, _: &str, _: &[Value]) -> Result<Answer, DataError> {
            match self.0.clone() {
                Some(error) => Err(error),
                None => Ok(Answer::Later(crate::Request::continuation::<
                    crate::host_work::TestWork,
                >(1))),
            }
        }
    }

    // `docs/reference.md`, "Rust data sources": a resource the build left
    // unbaked is asked at boot. `Unavailable`, `UnknownSource`, `BadArguments`
    // and `Interface` from `answer` refuse the boot. On a resource with a
    // value to show (here its type's zero), `Failed` boots with it failed,
    // `DeferredAtBake` and `Answer::Later` boot with it pending, and `Overrun`
    // boots pending, is asked again at 250 ms and 1 s, and fails on the third.
    // A row that is another's `else source()` has nothing to show, and each of
    // those refuses the boot there.
    #[test]
    fn what_an_answer_at_boot_does_by_its_kind() {
        let plan = |fallback: bool| {
            let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
            let string = b.primitive(TypeKind::String);
            let arg = b.constant(&Value::Number(0.));
            let r = b.resource("r", "src", &[arg], string, None);
            if fallback {
                // `resource s = src(0) else source()`: `r` is `s`'s placeholder row.
                let s = b.resource("s", "src", &[arg], string, None);
                b.set_resource_placeholder(s, r);
            }
            b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
            b.finish().unwrap()
        };
        let boot_on = |plan, error| {
            Runner::boot(
                plan,
                NotReady(error),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
        };
        let boot = |error| boot_on(plan(false), error);
        for error in [
            DataError::Unavailable("storage is not ready".into()),
            DataError::UnknownSource("src".into()),
            DataError::BadArguments("no account".into()),
            DataError::Interface("the module trapped".into()),
        ] {
            assert!(
                matches!(
                    boot(Some(error.clone())),
                    Err(RunnerError::Data { ref resource, error: ref refused }) if resource == "r" && *refused == error
                ),
                "{error:?} refuses the boot"
            );
        }
        let failed = boot(Some(DataError::Failed(
            crate::failure::FailureCode::Storage,
            "storage is not ready".into(),
            String::new(),
        )))
        .unwrap();
        assert_eq!(failed.resource("r"), Some(&Value::str("")));
        assert_eq!(
            failed.failed_resources(),
            vec![("r", "storage is not ready")]
        );
        assert_eq!(
            failed.resources[0].failed_why.as_ref().map(|f| f.code),
            Some(crate::failure::FailureCode::Storage)
        );
        assert!(!failed.resources[0].pending);
        for pending in [
            Some(DataError::DeferredAtBake {
                message: "at bake".into(),
                warning: false,
            }),
            None,
        ] {
            let deferred = boot(pending).unwrap();
            assert!(deferred.resources[0].pending);
            assert!(deferred.bake_warnings().is_empty());
        }
        let why = "exactTimeout: a stream has no timeout";
        let mut warned = boot(Some(DataError::DeferredAtBake {
            message: why.into(),
            warning: true,
        }))
        .unwrap();
        for _ in 0..2 {
            warned.refresh_next.push(0);
            warned.settle(false).unwrap();
        }
        assert_eq!(warned.bake_warnings().len(), 1);
        assert!(warned.bake_warnings()[0].contains("resource `r`"));
        assert!(warned.bake_warnings()[0].contains(why));
        warned.data.0 = Some(DataError::DeferredAtBake {
            message: "exactIdleTimeout must be an integer".into(),
            warning: true,
        });
        warned.refresh_next.push(0);
        warned.settle(false).unwrap();
        assert_eq!(warned.bake_warnings().len(), 2);
        let mut overrun = boot(Some(DataError::Overrun("over budget".into()))).unwrap();
        assert!(overrun.resources[0].pending && overrun.failed_resources().is_empty());
        let t0 = overrun.now_ms();
        overrun.advance(t0 + 250.).unwrap();
        assert!(overrun.resources[0].pending && overrun.failed_resources().is_empty());
        overrun.advance(t0 + 1250.).unwrap();
        assert!(!overrun.resources[0].pending);
        assert_eq!(overrun.failed_resources(), vec![("r", "over budget")]);
        // The same plan with `r` as `s`'s `else source()` row: each of the
        // kinds that booted above refuses, `Failed` and `Overrun` as `r`'s,
        // and an answer later as `s`'s, whose placeholder must answer now.
        let fallback = boot_on(plan(true), None).err();
        assert!(
            matches!(&fallback, Some(RunnerError::Data { resource, error: DataError::Unavailable(why) })
                if resource == "s" && why.contains("a placeholder answers now")),
            "{fallback:?}"
        );
        for error in [
            DataError::Failed(
                crate::failure::FailureCode::Storage,
                "not ready".into(),
                String::new(),
            ),
            DataError::Overrun("over budget".into()),
        ] {
            assert!(
                matches!(boot_on(plan(true), Some(error.clone())), Err(RunnerError::Data { ref resource, error: ref refused }) if resource == "r" && *refused == error),
                "{error:?} refuses the boot of a placeholder row"
            );
        }
        let deferred = boot_on(
            plan(true),
            Some(DataError::DeferredAtBake {
                message: "at bake".into(),
                warning: false,
            }),
        )
        .err();
        assert!(
            matches!(&deferred, Some(RunnerError::Data { resource, .. }) if resource == "s"),
            "{deferred:?}"
        );
    }

    fn said(r: &Runner<Later>) -> Vec<String> {
        r.journal()
            .filter(|l| l.contains("times in a second"))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_resource_asked_again_and_again_with_new_arguments_is_said_once_in_development() {
        let mut r = runner();
        r.admit_live(None);
        r.churn.answering = true;
        for n in 0..(2 * CHURN_ASKS) {
            r.query(0, &[Value::Number(f64::from(n) + 1.)]).unwrap();
        }
        let lines = said(&r);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains(
                "`r` was asked 50 times in a second, its arguments new each time (argument 1 last)"
            ),
            "{}",
            lines[0]
        );
        // Asks an event's commit makes (typing into a search field, the
        // clock frozen) are not churn; nor the same arguments again, or new
        // ones a second apart.
        let mut r = runner();
        r.admit_live(None);
        for n in 0..(2 * CHURN_ASKS) {
            r.query(0, &[Value::Number(f64::from(n) + 1.)]).unwrap();
        }
        assert!(said(&r).is_empty());
        r.churn.answering = true;
        for n in 0..(2 * CHURN_ASKS) {
            r.query(0, &[Value::Number(1.)]).unwrap();
            r.now_ms = 1001. * f64::from(n);
            r.query(0, &[Value::Number(f64::from(n) + 2.)]).unwrap();
        }
        assert!(said(&r).is_empty());
        // A production build says nothing.
        let mut r = runner();
        r.churn.answering = true;
        for n in 0..(2 * CHURN_ASKS) {
            r.query(0, &[Value::Number(f64::from(n) + 1.)]).unwrap();
        }
        assert!(said(&r).is_empty());
    }

    // LLP 1146 D3 and D4: while measuring, `perf` counts each resource's asks,
    // and the churn line is an alert the host writes to its platform's log.
    #[test]
    fn asks_are_counted_for_perf_and_churn_is_an_alert_while_measuring() {
        let mut r = runner();
        r.measure(true, false);
        r.admit_live(None);
        r.churn.answering = true;
        for n in 0..=CHURN_ASKS {
            r.query(0, &[Value::Number(f64::from(n) + 1.)]).unwrap();
        }
        let reply = crate::perf::reply(&r, "{\"op\":\"perf\"}");
        assert!(
            reply.contains(&format!(
                "\"resources\":[{{\"name\":\"r\",\"asked\":{}}}]",
                CHURN_ASKS + 1
            )),
            "{reply}"
        );
        let alerts = r.take_alerts();
        assert!(
            alerts.iter().any(|l| l.contains("times in a second")),
            "{alerts:?}"
        );
    }
}
