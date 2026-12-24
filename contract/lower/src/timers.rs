//! A root task's timer row: its schedule and, for a gated task, its gate
//! and key as plan code (LLP 1092 D9), compiled the way a slot's
//! initializer is and evaluated by the runner at each commit.

use crate::{err_one, LowerError, Lowerer};
use contract_syntax::{Expr, File, Sequence, Task, TaskKind};
use contract_types::Scope;
use exact_plan::{SequencesRow, Value};

/// Apply the same interval rule to literals and to delays resolved at build time.
pub fn timer_interval(t: &Task, ms: f64) -> Result<u32, Vec<LowerError>> {
    if ms.is_finite() && ms.fract() == 0.0 && ms >= 1.0 && ms <= u32::MAX as f64 {
        return Ok(ms as u32);
    }
    let word = if t.kind == TaskKind::Every {
        "every"
    } else {
        "after"
    };
    let hint = match t.kind {
        TaskKind::After if ms < 1.0 => ": write `after(1, …)`, the soonest, which runs a commit after the one that armed it, as the web's `setTimeout(f, 0)` runs after the current task",
        TaskKind::Every if ms < 1.0 => ": a tick each display frame is `every(frame, …)`",
        _ if ms > u32::MAX as f64 => ". Use at most 4,294,967,295 ms",
        _ => "",
    };
    Err(err_one(
        "lower-timer-interval",
        format!("`{word}` needs a whole number of milliseconds, at least 1; given {ms}{hint}"),
        t.timer.2,
    ))
}

fn check_duration(t: &Task) -> Result<(), Vec<LowerError>> {
    if matches!(t.timer.0, Expr::Number(..)) {
        return Ok(());
    }
    if t.kind != TaskKind::After {
        return Err(err_one(
            "lower-timer-literal",
            "`every` needs a literal interval such as `every(1000, …)`. For a delay that changes between attempts, use `after(delay, action)` on a task keyed by the attempt.",
            t.timer.0.span(),
        ));
    }
    if t.gate.is_none() && t.key.is_none() {
        return Err(err_one(
            "lower-timer-computed",
            format!(
                "Give `task {}` a `when` or `key=` to read the delay when it arms. For a mount task, write a literal such as `after(1000, …)`.",
                t.name
            ),
            t.timer.0.span(),
        ));
    }
    Ok(())
}

impl Lowerer<'_> {
    /// Root tasks in declaration order, followed by one row per child use.
    pub(crate) fn timers(&mut self, file: &File, scope: &Scope) -> Result<(), Vec<LowerError>> {
        let tasks = &self.root.tasks;
        // Check durations as written. Substituting a literal input can hide
        // an invalid interval. Only a refused declaration needs a use lookup.
        for t in &file.components[0].tasks {
            check_duration(t)?;
        }
        let own = file.components[0].tasks.len();
        if tasks.len() > own {
            for t in file.components.iter().skip(1).flat_map(|c| &c.tasks) {
                let Err(errors) = check_duration(t) else {
                    continue;
                };
                if tasks[own..].iter().any(|row| row.span == t.span) {
                    return Err(errors);
                }
            }
        }
        for t in tasks {
            self.task(t, scope)?;
        }
        Ok(())
    }

    /// A framed def's own tasks, under its name tables: one row each, run once per
    /// mounted instance in its frame (`component_def_timers`).
    pub(crate) fn def_timers(
        &mut self,
        def: exact_plan::ComponentDefsId,
        tasks: &[Task],
        scope: &Scope,
    ) -> Result<(), Vec<LowerError>> {
        for t in tasks {
            check_duration(t)?;
        }
        let start = self.b.plan().timers.len() as u32;
        for t in tasks {
            self.task(t, scope)?;
        }
        let len = self.b.plan().timers.len() as u32 - start;
        self.b
            .component_def_timers(def, exact_plan::TimersRange { start, len });
        Ok(())
    }

    /// One task's timer row, its action named in the current name tables.
    fn task(&mut self, t: &Task, scope: &Scope) -> Result<(), Vec<LowerError>> {
        {
            let action = self.actions[self.action_names[t.timer.1.as_str()]];
            let id = if t.kind == TaskKind::Change {
                if t.key.is_none() || !t.options.is_empty() {
                    return Err(err_one(
                        "lower-change-task",
                        "`change(action)` requires `task NAME [when COND] key=EXPR` and takes no scheduling options",
                        t.span,
                    ));
                }
                self.b.change_task(action)
            } else if t.kind == TaskKind::Frame {
                self.b.frame_timer(action)
            } else if let Expr::Number(ms, _) = &t.timer.0 {
                let ms = timer_interval(t, *ms)?;
                self.b.timer(ms, action, t.kind == TaskKind::After)
            } else {
                check_duration(t)?;
                let delay = self.expr_code(&t.timer.0, scope, 0).map_err(|e| vec![e])?;
                self.cx.delays.push(t.clone());
                self.b.computed_after(delay, action)
            };
            let mut wait = 0;
            let mut maximum = 0;
            let mut tolerance = 0;
            let mut seen = std::collections::HashSet::new();
            for (name, value, span) in &t.options {
                let invalid = || {
                    err_one("lower-timer-wait", "Use one `wait=frame|update|scrollend|idle` with optional `max=1..4294967295` for scrollend or idle, or `tolerance=0..4294967295`. Values must be literal whole milliseconds; specify each option once", *span)
                };
                if !seen.insert(name) {
                    return Err(invalid());
                }
                match (name.as_str(), value) {
                    ("wait", Expr::Ident(word, _)) => {
                        wait = match word.as_str() {
                            "frame" => 1,
                            "update" => 2,
                            "scrollend" => 3,
                            "idle" => 4,
                            _ => return Err(invalid()),
                        };
                    }
                    ("max", Expr::Number(ms, _))
                        if ms.is_finite()
                            && ms.fract() == 0.0
                            && *ms >= 1.0
                            && *ms <= u32::MAX as f64 =>
                    {
                        maximum = *ms as u32
                    }
                    ("tolerance", Expr::Number(ms, _))
                        if ms.is_finite()
                            && ms.fract() == 0.0
                            && *ms >= 0.0
                            && *ms <= u32::MAX as f64 =>
                    {
                        tolerance = *ms as u32
                    }
                    _ => return Err(invalid()),
                }
            }
            if (tolerance != 0 && (wait != 0 || t.kind == TaskKind::Frame))
                || (wait != 0 && t.kind == TaskKind::Frame)
                || (maximum != 0 && wait < 3)
            {
                return Err(err_one(
                    "lower-timer-wait",
                    "Use `wait=` on a millisecond timer and `max=` only with scrollend or idle. Positive `tolerance=` is an alternative to `wait=`, and cannot be used on a frame task",
                    t.timer.2,
                ));
            }
            self.b.set_timer_wait(id, wait, maximum);
            self.b.set_timer_tolerance(id, tolerance);
            self.b.set_timer_name(id, &t.name);
            let code = |l: &mut Self, e: &Option<Expr>| {
                e.as_ref()
                    .map(|e| l.expr_code(e, scope, 0))
                    .transpose()
                    .map_err(|e| vec![e])
            };
            let gate = code(self, &t.gate)?;
            // `key=` alone is `when true key=…` (D7).
            let gate = gate.or_else(|| {
                t.key
                    .is_some()
                    .then(|| self.b.constant(&exact_plan::Value::Bool(true)))
            });
            let key = code(self, &t.key)?;
            self.b.set_timer_gate(id, gate, key);
        }
        Ok(())
    }

    /// Every sequence of the root (LLP 1125 D2), in declaration order: its
    /// gate and key as a task's, and each `play` argument as plan code, an
    /// omitted one a constant: `bpm=` 120, the prior that clock in (`clock=`,
    /// D9) plays at until it has heard enough ticks.
    pub(crate) fn sequences(
        &mut self,
        sequences: &[Sequence],
        scope: &Scope,
    ) -> Result<(), Vec<LowerError>> {
        for q in sequences {
            let code = |l: &mut Self, e: Option<&Expr>, default: Value| match e {
                Some(e) => l.expr_code(e, scope, 0).map_err(|e| vec![e]),
                None => Ok(l.b.constant(&default)),
            };
            let always = Value::Bool(true);
            let gated = q.gate.is_some() || q.key.is_some();
            let gate = code(self, q.gate.as_ref(), always.clone())?;
            let key = code(self, q.key.as_ref(), always)?;
            let tracks = code(self, Some(&q.tracks), Value::Number(0.0))?;
            let bpm = code(self, q.option("bpm"), Value::Number(120.0))?;
            let from = code(self, q.option("from"), Value::Number(0.0))?;
            let count_in = code(self, q.option("countIn"), Value::list(Vec::new()))?;
            let clock = code(self, q.option("clock"), Value::str(""))?;
            let clock_out = code(self, q.option("clockOut"), Value::str(""))?;
            let ended = q.ended.as_ref().map(|(name, _)| {
                self.actions[self
                    .root
                    .actions
                    .iter()
                    .position(|a| &a.name == name)
                    .unwrap()]
            });
            let name = self.b.str(&q.name);
            self.b.sequence(SequencesRow {
                name,
                gated,
                gate,
                keyed: q.key.is_some(),
                key,
                tracks,
                bpm,
                from,
                count_in,
                clock,
                clock_out,
                ended,
            });
        }
        Ok(())
    }
}
