//! `difftest lowering`: translation validation of the real compiler.
//!
//! For each case the Rust compiler's plan supplies the bytecode of every
//! derive, root slot initializer, resource argument and action body. A
//! generated Lean module (`Contract.LowerCheck`) decodes each body, runs it
//! on the VM model (`Contract.Vm`) in the configurations the semantics
//! reaches along the case's script, and compares the result with `eval`
//! (an action: `exec`'s effects); it also compares each body with what
//! `Contract.Lower` compiles from the semantics' syntax, instruction for
//! instruction. A disagreement between the VM run and the semantics is a
//! divergence; a structural difference is reported, not a failure.

use crate::leanrun::{self, LeanCase};
use crate::script::Case;
use crate::{clone_case, compile, prepare, work_dir, Verdict};
use contract::lean::string;
use exact_plan::{Opcode, Operand, Plan, Stdlib};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// One case ready for the Lean module.
struct Ready {
    lean: LeanCase,
    plan: String,
}

/// Why a case was not prepared for Lean.
enum PrepFailure {
    Refused(String),
    Emit(String),
    Unsupported(String),
}

/// A case, ready for Lean or why not.
type Entry = (Case, Option<Ready>, Option<PrepFailure>);

/// What one case's check reported.
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    sum: [u64; 7],
    boot_refused: bool,
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// The plan as a `LowerCheck.PlanInfo` term.
fn plan_info(plan: &Plan, shared: &[(String, String)]) -> String {
    let strings: Vec<String> = plan.strings.iter().map(string).collect();
    let types: Vec<String> = plan
        .types
        .iter()
        .map(|t| format!("({}, {})", string(plan.str(t.name)), t.fields.len))
        .collect();
    let slots: Vec<String> = plan
        .slots
        .iter()
        .map(|s| format!("({}, {})", string(plan.str(s.name)), s.owner.is_some()))
        .collect();
    let derives: Vec<String> = plan
        .derives
        .iter()
        .map(|d| string(plan.str(d.name)))
        .collect();
    let resources: Vec<String> = plan
        .resources
        .iter()
        .map(|r| string(plan.str(r.name)))
        .collect();
    let mutations: Vec<String> = plan
        .mutations
        .iter()
        .map(|m| format!("({}, {})", string(plan.str(m.name)), m.slot.0))
        .collect();
    let mut bodies = Vec::new();
    let body = |kind: &str, name: &str, code: &[u8], writes: &[u32]| {
        let w: Vec<String> = writes.iter().map(u32::to_string).collect();
        format!(
            "{{ kind := {kind}, name := {}, bytes := \"{}\", writes := [{}] }}",
            string(name),
            hex(code),
            w.join(", ")
        )
    };
    let mut executables = Vec::new();
    for d in &plan.derives {
        let mut declaration = body(".derive", plan.str(d.name), plan.code(d.body), &[]);
        if d.unsettled {
            let owner = d.owner.map_or(".none".into(), |a| {
                format!(".some {}", plan.arm(a).region.0)
            });
            executables.push(format!("some (\"{}\", {owner})", hex(plan.code(d.body))));
            if let Some((_, source)) = shared.iter().find(|(n, _)| n == plan.str(d.name)) {
                declaration.pop();
                declaration.push_str(&format!(
                    ", source := some {source}, executable := true, owner := {owner} }}"
                ));
            }
        } else {
            executables.push(".none".into());
        }
        bodies.push(declaration);
    }
    for (i, s) in plan.slots.iter().enumerate() {
        let id = exact_plan::SlotsId(i as u32);
        // Owned slots initialize in their arm's frames; a late slot after
        // boot settlement; the router, locale and format slots are outside
        // the semantics.
        if s.owner.is_some()
            || s.late
            || plan.router == Some(id)
            || plan.locale == Some(id)
            || plan.format == Some(id)
            || plan.mutations.iter().any(|m| m.slot == id)
        {
            continue;
        }
        bodies.push(body(".slot", plan.str(s.name), plan.code(s.init), &[]));
    }
    for r in &plan.resources {
        let name = plan.str(r.name);
        // A list's arguments read its element as a parameter, which the
        // semantics binds as a local (`settleEach`): not this check's.
        if name.contains('#') || r.each.len != 0 {
            continue;
        }
        for (k, a) in r.args.iter().enumerate() {
            let code = plan.code(plan.arg(a).expr);
            bodies.push(body(&format!("(.resource {k})"), name, code, &[]));
        }
    }
    for a in &plan.actions {
        let writes: Vec<u32> = a.writes.iter().map(|w| plan.write(w).slot.0).collect();
        bodies.push(body(
            ".action",
            plan.str(a.name),
            plan.code(a.body),
            &writes,
        ));
    }
    let functions: Vec<String> = plan
        .functions
        .iter()
        .map(|f| format!("({}, \"{}\")", f.arity, hex(plan.code(f.body))))
        .collect();
    format!(
        "{{ strings := #[{}],\n    types := #[{}],\n    slots := [{}],\n    derives := [{}],\n    executables := [{}],\n    resources := [{}],\n    mutations := [{}],\n    functions := [{}],\n    bodies := [{}] }}",
        strings.join(", "),
        types.join(", "),
        slots.join(", "),
        derives.join(", "),
        executables.join(", "),
        resources.join(", "),
        mutations.join(", "),
        functions.join(", "),
        bodies.join(",\n      ")
    )
}

/// The roster and the opcode table, as the plan crate has them.
fn tables() -> String {
    let roster: Vec<String> = Stdlib::ALL
        .iter()
        .map(|f| format!("({}, {})", string(f.name()), f.arity()))
        .collect();
    let mut ops = Vec::new();
    for w in 0..=255u8 {
        let Some(op) = Opcode::from_wire(w) else {
            continue;
        };
        let layout: Vec<&str> = op
            .operands()
            .iter()
            .map(|o| match o {
                Operand::U8 => ".u8",
                Operand::U16 => ".u16",
                Operand::U32 => ".u32",
                Operand::F64 => ".f64",
                Operand::Str => ".str",
                Operand::Enum(_) => ".enum",
                Operand::Idx(_) => ".idx",
            })
            .collect();
        ops.push(format!(
            "({}, [{}])",
            string(&format!("{op:?}")),
            layout.join(", ")
        ));
    }
    format!(
        "def roster : Array (String × Nat) := #[{}]\n\ndef rustOpcodes : List (String × List Contract.Vm.Operand) := [{}]\n\n",
        roster.join(", "),
        ops.join(", ")
    )
}

fn module(cases: &[Ready]) -> String {
    let mut s = String::from(
        "import Contract.LowerCheck\nopen Contract\n\nset_option maxRecDepth 100000\nset_option maxHeartbeats 0\n\n",
    );
    s.push_str(&tables());
    for c in cases {
        let n = &c.lean.name;
        s.push_str(&c.lean.program);
        let _ = write!(
            s,
            "\ndef {n}_oracle : Oracle := OracleText.parse! {}\n\ndef {n}_events : List Observe.ScriptEvent := [{}]\n\ndef {n}_plan : LowerCheck.PlanInfo :=\n  {}\n\n",
            string(&c.lean.oracle),
            c.lean.events.join(", "),
            c.plan
        );
    }
    s.push_str("def main : IO Unit := do\n  for l in LowerCheck.checkOpcodes rustOpcodes do IO.println l\n");
    for (i, c) in cases.iter().enumerate() {
        let _ = writeln!(
            s,
            "  IO.println \"#case {i}\"\n  for l in LowerCheck.check {n} {n}_oracle {n}_events {n}_plan roster do IO.println l",
            n = c.lean.name
        );
    }
    s
}

/// Run one batch in one Lean process: the opcode lines, then each case's.
fn run_batch(cases: &[Ready], dir: &Path, tag: &str) -> Result<(Vec<String>, Vec<Report>), String> {
    let text = module(cases);
    let text = leanrun::run_module(&text, dir, tag)?.join("\n");
    let mut head = Vec::new();
    let mut reports: Vec<Report> = Vec::new();
    for line in text.lines() {
        if line.starts_with("#case ") {
            reports.push(Report::default());
            continue;
        }
        let Some(r) = reports.last_mut() else {
            head.push(line.to_string());
            continue;
        };
        if let Some(rest) = line.strip_prefix("sum ") {
            for (k, n) in rest.split(' ').enumerate().take(7) {
                r.sum[k] = n.parse().unwrap_or(0);
            }
        } else if line == "# boot refused" {
            r.boot_refused = true;
        } else {
            r.lines.push(line.to_string());
        }
    }
    if reports.len() != cases.len() {
        return Err(format!(
            "{}: expected {} cases, got {}",
            dir.join(format!("{tag}-{}.lean", std::process::id()))
                .display(),
            cases.len(),
            reports.len()
        ));
    }
    Ok((head, reports))
}

/// A STRUCT, REFUSED or BOTH line's category: the body kind and the message,
/// names and indices left out.
fn category(line: &str) -> String {
    let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
    let mut words = rest.split(' ');
    let kind = words.next().unwrap_or("");
    let kind = kind.split('-').next().unwrap_or(kind);
    let _name = words.next();
    let msg: Vec<&str> = words.collect();
    let msg = msg.join(" ");
    let msg = match tag {
        // "<what>: vm traps T / semantics fails: E": keep T and E.
        "BOTH" => match line.split_once(": ") {
            Some((_, d)) => d
                .split('`')
                .enumerate()
                .map(|(i, p)| if i % 2 == 1 { "`…`" } else { p })
                .collect(),
            None => msg,
        },
        // "at <i>: rust X, lean Y": keep the two opcodes.
        "STRUCT" => match msg.split_once(": ") {
            Some((_, d)) => d
                .split(", ")
                .map(|part| {
                    let mut w = part.split(' ');
                    let side = w.next().unwrap_or("");
                    let op = w.next().unwrap_or("");
                    format!("{side} {op}")
                })
                .collect::<Vec<_>>()
                .join(", "),
            None => msg,
        },
        _ => msg
            .split('`')
            .enumerate()
            .map(|(i, p)| if i % 2 == 1 { "`…`" } else { p })
            .collect(),
    };
    format!("{tag} {kind}: {msg}")
}

/// Run the cases; print divergences and categories; whether all agreed.
pub fn run(
    cases: Vec<Case>,
    batch: usize,
    tag: &str,
    strict_refusals: bool,
) -> Result<bool, String> {
    leanrun::build()?;
    let mut prepared: Vec<Entry> = Vec::new();
    for (i, case) in cases.into_iter().enumerate() {
        let index = i % batch.max(1);
        match prepare(&case, index) {
            Ok(p) => {
                let plan = compile(&case).map_err(|e| format!("{}: {e}", case.name))?;
                let shared = contract::lean::shared_expressions(&case.source, case.path.as_deref())
                    .map_err(|e| format!("{}: sharing expressions: {e}", case.name))?;
                let ready = Ready {
                    lean: clone_case(&p.lean),
                    plan: plan_info(&plan, &shared),
                };
                prepared.push((case, Some(ready), None));
            }
            Err(Verdict::Refused(e)) => prepared.push((case, None, Some(PrepFailure::Refused(e)))),
            Err(Verdict::Emit(e)) => prepared.push((case, None, Some(PrepFailure::Emit(e)))),
            Err(Verdict::Unsupported(why)) => {
                prepared.push((case, None, Some(PrepFailure::Unsupported(why))))
            }
            Err(_) => prepared.push((
                case,
                None,
                Some(PrepFailure::Unsupported("not prepared".into())),
            )),
        }
    }
    let chunks: Vec<&[Entry]> = prepared.chunks(batch.max(1)).collect();
    let jobs = std::env::var("DIFFTEST_JOBS")
        .ok()
        .and_then(|j| j.parse::<usize>().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1))
        });
    type Batch = Result<(Vec<String>, Vec<Report>), String>;
    let results: Vec<std::sync::Mutex<Option<Batch>>> =
        chunks.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(chunks.len()) {
            scope.spawn(|| loop {
                let b = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(chunk) = chunks.get(b) else { break };
                // Each batch's own copies: `Ready` holds no shared state.
                let ready: Vec<Ready> = chunk
                    .iter()
                    .filter_map(|(_, r, _)| r.as_ref())
                    .map(|r| Ready {
                        lean: clone_case(&r.lean),
                        plan: r.plan.clone(),
                    })
                    .collect();
                let r = run_batch(&ready, &work_dir(), &format!("{tag}-{b}"));
                *results[b].lock().expect("result slot") = Some(r);
            });
        }
    });
    let batches: Vec<(Vec<String>, Vec<Report>)> = results
        .into_iter()
        .map(|r| {
            r.into_inner()
                .expect("result slot")
                .expect("every batch ran")
        })
        .collect::<Result<_, _>>()?;
    summarize_chunks(&chunks, batches, strict_refusals)
}

fn summarize_chunks(
    chunks: &[&[Entry]],
    batches: Vec<(Vec<String>, Vec<Report>)>,
    strict_refusals: bool,
) -> Result<bool, String> {
    let dir = work_dir().join("failures");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut failed = false;
    let mut kept = 0;
    let mut opcodes_reported = false;
    let mut total = [0u64; 7];
    let (mut checked, mut skipped, mut boot_refused) = (0, 0, 0);
    let mut categories: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    for (chunk, (head, reports)) in chunks.iter().zip(batches) {
        if !opcodes_reported {
            for l in &head {
                println!("{l}");
                failed = true;
            }
            opcodes_reported = true;
        }
        let mut reports = reports.into_iter();
        for (case, ready, why) in chunk.iter() {
            if ready.is_none() {
                skipped += 1;
                match why {
                    Some(PrepFailure::Emit(e)) => {
                        println!("EMIT {}: {e}", case.name);
                        failed = true;
                    }
                    Some(PrepFailure::Refused(e)) => {
                        if strict_refusals {
                            println!("REFUSED {}: {e}", case.name);
                            failed = true;
                        }
                    }
                    Some(PrepFailure::Unsupported(why)) => {
                        println!("SKIPPED {}: {why}", case.name);
                    }
                    None => {}
                }
                continue;
            }
            let r = reports.next().expect("one report per prepared case");
            checked += 1;
            if r.boot_refused {
                boot_refused += 1;
            }
            for (t, n) in total.iter_mut().zip(r.sum) {
                *t += n;
            }
            let mut bad = false;
            for l in &r.lines {
                if l.starts_with("DIVERGE") || l.starts_with("UNDECODED") {
                    println!("{l}  [{}]", case.name);
                    bad = true;
                } else if l.starts_with("STRUCT")
                    || l.starts_with("REFUSED")
                    || l.starts_with("BOTH")
                {
                    let e = categories.entry(category(l)).or_default();
                    e.0 += 1;
                    if e.1.len() < 3 {
                        e.1.push(format!("{} [{}]", l, case.name));
                    }
                }
            }
            if bad {
                failed = true;
                kept += 1;
                let stem = dir.join(format!("{}-lowering-{kept}", std::process::id()));
                let events: Vec<String> = case.events.iter().map(|e| e.label()).collect();
                let _ = std::fs::write(stem.with_extension("contract"), &case.source);
                let _ = std::fs::write(stem.with_extension("events"), events.join("\n"));
                let _ = std::fs::write(stem.with_extension("lean.txt"), r.lines.join("\n"));
                println!("  kept: {}.{{contract,events,lean.txt}}", stem.display());
            }
        }
    }
    for (cat, (n, examples)) in &categories {
        println!("{n:6} {cat}");
        for e in examples {
            println!("         e.g. {e}");
        }
    }
    let [agree, both, diverge, same, differ, refused, undecoded] = total;
    println!(
        "difftest lowering: {checked} cases checked ({skipped} not compiled, {boot_refused} boot refused): runs {agree} agree, {both} both fail, {diverge} diverge; bodies {same} identical to Contract.Lower, {differ} differ, {refused} refused by it, {undecoded} undecoded"
    );
    Ok(!failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{self, Event};
    use exact_plan::{builder::PlanBuilder, DerivesId, Value};

    #[test]
    fn emit_failures_always_fail_lowering_and_refusals_fail_in_corpus_mode() {
        let entry = |name: &str, why: PrepFailure| -> Vec<Entry> {
            let case = Case {
                name: name.into(),
                seed: None,
                path: None,
                source: String::new(),
                events: Vec::new(),
                stored: false,
                launch: Default::default(),
                prerendered: false,
            };
            vec![(case, None, Some(why))]
        };
        let passes = |entries: &Vec<Entry>, strict: bool| {
            summarize_chunks(&[entries], vec![(Vec::new(), Vec::new())], strict).unwrap()
        };
        let emit = entry(
            "corpus/emit.contract:1",
            PrepFailure::Emit("unsupported syntax".into()),
        );
        assert!(
            !passes(&emit, false),
            "an emit failure fails random lowering"
        );
        assert!(
            !passes(&emit, true),
            "an emit failure fails corpus lowering"
        );
        let refused = entry(
            "corpus/refused.contract:1",
            PrepFailure::Refused("compile error".into()),
        );
        assert!(passes(&refused, false), "a random program may be refused");
        assert!(!passes(&refused, true), "a corpus refusal fails");
        let skipped = entry(
            "corpus/skipped.contract:1",
            PrepFailure::Unsupported("not prepared".into()),
        );
        assert!(passes(&skipped, true), "outside the model is skipped");
    }

    #[test]
    #[ignore = "async lane: needs the Lean toolchain"]
    fn executable_rows_are_checked_against_their_substituted_source() {
        leanrun::build().unwrap();
        let source = "component App\n  state n = 1\n  view\n    Child(n=n)\ncomponent Child\n  props\n    n: number\n  derive expensive = n + 1\n  derive value = expensive + expensive\n  view\n    text `${value}`\ntest \"row\"\n  expect state n == 1\n";
        let case = script::scripted("lowering-shared", source, None)
            .unwrap()
            .remove(0)
            .case;
        let plan = compile(&case).unwrap();
        let shared = contract::lean::shared_expressions(source, None).unwrap();
        let row = plan.derives.iter().position(|d| d.unsettled).unwrap();
        let mut broken = PlanBuilder::from_plan(plan.clone());
        let wrong = broken.constant(&Value::Number(7.0));
        broken.set_derive_body(DerivesId(row as u32), wrong);
        let broken = broken.finish().unwrap();
        let cases = [&plan, &broken]
            .iter()
            .enumerate()
            .map(|(i, p)| Ready {
                lean: prepare(&case, i).unwrap().lean,
                plan: plan_info(p, &shared),
            })
            .collect::<Vec<_>>();
        let (head, reports) = run_batch(&cases, &work_dir(), "lowering-shared-test").unwrap();
        assert!(head.is_empty(), "{head:?}");
        assert!(reports[0].sum[0] >= 3, "{:?}", reports[0].lines);
        assert_eq!(reports[0].sum[2], 0, "{:?}", reports[0].lines);
        assert_eq!(reports[0].sum[5], 0, "{:?}", reports[0].lines);
        assert!(reports[1].sum[2] > 0, "{:?}", reports[1].lines);
    }

    #[test]
    #[ignore = "async lane: needs the Lean toolchain"]
    fn landings_check_the_configuration_after_queued_continuations() {
        leanrun::build().unwrap();
        let source = include_str!("../../corpus/trace/queue.contract")
            .replace("  state n = 0", "  state n = 0\n  derive observed = n");
        let mut case = script::scripted("lowering-land", &source, None)
            .unwrap()
            .remove(0)
            .case;
        // No later clock or input may land the work on the checker's behalf.
        case.events.truncate(2);
        assert_eq!(case.events, [Event::Tap("save".into()), Event::InputLand]);
        let plan = compile(&case).unwrap();
        let mut broken = PlanBuilder::from_plan(plan.clone());
        let zero = broken.constant(&Value::Number(0.0));
        broken.set_derive_body(DerivesId(0), zero);
        let broken = broken.finish().unwrap();
        let mut cases = Vec::new();
        for landing in [Event::InputLand, Event::Land] {
            case.events[1] = landing;
            for plan in [&plan, &broken] {
                cases.push(Ready {
                    lean: prepare(&case, cases.len()).unwrap().lean,
                    plan: plan_info(plan, &[]),
                });
            }
        }
        let (head, reports) = run_batch(&cases, &work_dir(), "lowering-land-test").unwrap();
        assert!(head.is_empty(), "{head:?}");
        for pair in reports.chunks_exact(2) {
            let [good, broken] = pair else { unreachable!() };
            assert!(!good.boot_refused && !broken.boot_refused);
            assert!(good.sum[0] > 0);
            assert!(good.lines.is_empty(), "{:?}", good.lines);
            assert_eq!(good.sum[2], 0);
            assert_eq!(broken.sum[2], 1, "{:?}", broken.lines);
            let vm = format!(
                "DIVERGE derive observed cfg2: vm {} ",
                crate::observe::number(0.0)
            );
            let sem = format!(" / semantics {} ", crate::observe::number(2.0));
            assert!(
                broken
                    .lines
                    .iter()
                    .any(|line| line.starts_with(&vm) && line.contains(&sem)),
                "{:?}",
                broken.lines
            );
        }
    }

    #[test]
    #[ignore = "async lane: needs the Lean toolchain"]
    fn seeded_swapped_same_typed_operands_diverge_under_distinguishing_valuations() {
        leanrun::build().unwrap();
        let good_src = "component App\n  state out = 0\n  action sub(a: number, b: number)\n    out = a - b\n  view\n    text `${out}`\ntest \"sub\"\n  expect state out == 0\n";
        let swapped_src = "component App\n  state out = 0\n  action sub(a: number, b: number)\n    out = b - a\n  view\n    text `${out}`\ntest \"sub\"\n  expect state out == 0\n";
        let good_case = script::scripted("lowering-sub-good", good_src, None)
            .unwrap()
            .remove(0)
            .case;
        let swapped_case = script::scripted("lowering-sub-swap", swapped_src, None)
            .unwrap()
            .remove(0)
            .case;
        let good_plan = compile(&good_case).unwrap();
        let swapped_plan = compile(&swapped_case).unwrap();
        // Compare the Lean semantics of `a - b` against both good bytecode (`a - b`)
        // and swapped bytecode (`b - a`). Distinguishing valuations MUST catch the swap!
        let cases = [&good_plan, &swapped_plan]
            .iter()
            .enumerate()
            .map(|(i, p)| Ready {
                lean: prepare(&good_case, i).unwrap().lean,
                plan: plan_info(p, &[]),
            })
            .collect::<Vec<_>>();
        let (head, reports) = run_batch(&cases, &work_dir(), "lowering-swap-test").unwrap();
        assert!(head.is_empty(), "{head:?}");
        assert_eq!(
            reports[0].sum[2], 0,
            "good plan diverged: {:?}",
            reports[0].lines
        );
        assert!(
            reports[1].sum[2] > 0,
            "swapped same-typed operands MUST diverge under distinguishing valuations: {:?}",
            reports[1].lines
        );
    }

    #[test]
    #[ignore = "async lane: needs the Lean toolchain"]
    fn payload_enum_and_id_match_between_lean_and_vm() {
        leanrun::build().unwrap();
        let src = r#"
type Note = {
  id: Id<Note, number>,
  title: string,
}
enum Draft = Clean | Editing(noteId: Id<Note, string>, text: string)
component App:
  state n = Note(id=parseId<Note, number>(1), title="Alpha")
  state draft = Draft.Clean
  state openId = parseId<Note, string>("1")
  derive matched = n.id == openId
  derive label = match draft { case Clean => "clean", case Editing(nid, txt) => nid == openId ? txt : "other" }
  action begin(txt: string):
    draft = Draft.Editing(openId, txt)
  action reset:
    draft = Draft.Clean
  view:
    text label
test "enum-id":
  expect state matched == true
  expect state label == "clean"
"#;
        let case = script::scripted("lowering-enum-id", src, None)
            .unwrap()
            .remove(0)
            .case;
        let plan = compile(&case).unwrap();
        let ready = Ready {
            lean: prepare(&case, 0).unwrap().lean,
            plan: plan_info(&plan, &[]),
        };
        let (head, reports) = run_batch(&[ready], &work_dir(), "lowering-enum-id-test").unwrap();
        assert!(head.is_empty(), "{head:?}");
        assert!(!reports[0].boot_refused, "{:?}", reports[0].lines);
        assert!(reports[0].sum[0] > 0, "{:?}", reports[0].lines);
        assert_eq!(
            reports[0].sum[2], 0,
            "payload enum + Id<T> diverged between Lean semantics and VM: {:?}",
            reports[0].lines
        );
    }
}
