//! Cases: a program and the events a host delivers to it.
//!
//! A corpus case is a `.contract` file with `test` blocks (LLP 1017 P7):
//! each block's inputs and clocks become primitive events, and its
//! `expect` lines are checked against the runner's observations. A random
//! case comes from [`crate::gen`].

use contract_syntax::{Expr, Step};

/// A host event, as both sides deliver it.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A press on the first element, in preorder, with this `testId`.
    Tap(String),
    /// A `change` carrying this text to the element with this `testId`.
    Type(String, String),
    /// Advance the clock by this many milliseconds, firing due timers.
    Clock(f64),
    /// A device mutation-clock advance, retained with its step when shrinking.
    TestClock(f64),
    /// Land armed mutation continuations and queued sends without firing timers.
    Land,
    /// The landing belonging to an input; printed and replayed as `land`.
    InputLand,
    /// A test's `answer source` line after boot: the source answers this
    /// JSON from now on, and every resource reading it is asked again.
    Answer(String, String),
    /// A key pressed with the element with this `testId` focused, by its
    /// chord (`"Escape"`, `"Shift+Enter"`). Keydown and keyup each follow
    /// the receiving element's path (`crate::observe`).
    Key(String, String),
}

/// The modifier keys named in a chord stay held through the press. The
/// pressed modifier itself changes on each edge, as in a host event.
pub(crate) fn key_press(chord: &str) -> [exact_runner::KeyboardEvent; 2] {
    let down = exact_runner::KeyboardEvent::chord(chord);
    let up = down.clone();
    let mut edges = [down, up];
    for (event, pressed) in edges.iter_mut().zip([true, false]) {
        match event.key.as_str() {
            "Shift" => event.held.shift = pressed,
            "Control" => event.held.ctrl = pressed,
            "Alt" => event.held.alt = pressed,
            "Meta" => event.held.meta = pressed,
            _ => {}
        }
    }
    edges
}

/// What a corpus test expects of the runner after the steps before it.
#[derive(Debug, Clone, PartialEq)]
pub enum Expect {
    /// Compare a resolved state value with literals using `==`, `!=`, `>=`, `<=` or `in`.
    /// State-path operands stop delivery under this synchronous oracle.
    State(String, contract_syntax::StateComparison, Vec<String>),
    /// `expect text "id" == "value"`.
    Text(String, String),
    /// `expect tree has|missing "id"`.
    Tree(String, bool),
}

/// One step of a script: an event, or an expectation.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Deliver an event.
    Event(Event),
    /// Check the last observation.
    Expect(Expect, contract_syntax::Span),
    /// A host-only expectation still drains the device test clock.
    Observe(contract_syntax::Span),
    /// Expanded from live runner tasks before the case is compared.
    Settle { span: contract_syntax::Span },
    /// Land once, then read state without advancing the clock.
    Until {
        path: String,
        literal: serde_json::Value,
        within: u64,
        span: contract_syntax::Span,
    },
}

/// A program and its script.
#[derive(Debug, Clone)]
pub struct Case {
    /// Where it came from: a file and test name, or a seed.
    pub name: String,
    /// An explicit oracle seed, retained when a case is renamed or shrunk.
    pub seed: Option<u64>,
    /// The Contract source.
    pub source: String,
    /// The events, in order.
    pub events: Vec<Event>,
    /// The file it was read from, when it resolves `use`s.
    pub path: Option<std::path::PathBuf>,
    /// Whether the device's store holds persisted states at launch
    /// (LLP 1116 D5, [`crate::oracle::Oracle::with_store`]); an authored
    /// test's starts empty.
    pub stored: bool,
    /// Whether the host builds every tab panel from boot on, as a page
    /// rendered ahead of its runtime does (LLP 1075.003 §9.14,
    /// `Runner::build_every_tab`); an authored test's panels wait.
    pub prerendered: bool,
    /// Fixed host facts supplied before boot.
    pub launch: exact_runner::time::Launch,
    /// What each source a test's leading `answer source` lines name answers
    /// from boot on, as JSON text, by source.
    pub answers: Vec<(String, String)>,
}

/// A corpus case: a [`Case`] whose script also holds expectations.
#[derive(Debug, Clone)]
pub struct Scripted {
    /// The case (its `events` are the script's events alone).
    pub case: Case,
    /// Events and expectations interleaved, as written.
    pub items: Vec<Item>,
    /// How far an authored block can be delivered.
    pub delivery: Delivery,
}

/// Delivery of an authored block under the synchronous oracle.
#[derive(Debug, Clone, Default)]
pub struct Delivery {
    /// Where delivery stopped: its authored location, kind and reason.
    pub stopped: Option<(contract_syntax::Span, String, String)>,
    /// Steps consumed before stopping, including expectations and ignored reads.
    pub taken: usize,
    /// The authored location of each delivered event.
    pub events: Vec<contract_syntax::Span>,
    /// Primitive events emitted for all settles in this block.
    pub settle_events: Option<usize>,
    /// Settles that still had due work after sixteen rounds.
    pub settle_bounds: usize,
    /// State waits met after their landing.
    pub until_met: usize,
    /// Advances issued by the device runner's mutation clock.
    pub mutation_events: usize,
    /// Mutation clocks that still issued requests after sixteen rounds.
    pub mutation_bounds: usize,
    /// The replayable expansion, including automatic clock steps.
    pub expansion: Option<std::path::PathBuf>,
}

/// Replay each change with the calls its source answered until its next change.
pub fn lean_events(events: &[Event], oracle: Option<&crate::oracle::Oracle>) -> Vec<String> {
    let mut revisions = std::collections::BTreeMap::new();
    events
        .iter()
        .map(|e| {
            let calls = if let Event::Answer(source, _) = e {
                let revision = revisions.entry(source).or_insert(0);
                *revision += 1;
                oracle.map_or_else(String::new, |o| o.calls_text(Some(source), *revision))
            } else {
                String::new()
            };
            e.lean(&calls)
        })
        .collect()
}

impl Event {
    /// Whether a host lands the event's work as an input's (`InputLand`).
    pub fn is_input(&self) -> bool {
        matches!(self, Event::Tap(_) | Event::Type(..) | Event::Key(..))
    }

    /// The step's label, exactly as `Contract.Observe.ScriptEvent.label` prints it.
    pub fn label(&self) -> String {
        match self {
            Event::Tap(t) => format!("tap {}", crate::observe::quote(t)),
            Event::Type(t, s) => format!(
                "type {} {}",
                crate::observe::quote(t),
                crate::observe::quote(s)
            ),
            Event::Clock(ms) | Event::TestClock(ms) => {
                format!("clock +{}", exact_runner::stdlib::format_number(*ms))
            }
            Event::Land | Event::InputLand => "land".into(),
            Event::Answer(source, json) => format!("answer source {source} with {json}"),
            Event::Key(t, k) => format!(
                "type {} key {}",
                crate::observe::quote(t),
                crate::observe::quote(k)
            ),
        }
    }

    /// The event as a `Contract.Observe.ScriptEvent` term.
    fn lean(&self, calls: &str) -> String {
        use contract::lean::string;
        match self {
            Event::Tap(t) => format!("(.tap {})", string(t)),
            Event::Type(t, s) => format!("(.change {} {})", string(t), string(s)),
            Event::Clock(ms) | Event::TestClock(ms) => {
                format!("(.clock (F64.ofBits 0x{:016x}))", ms.to_bits())
            }
            Event::Land | Event::InputLand => "(.land)".into(),
            Event::Answer(source, _) => format!(
                "(.answerSource {} {} (OracleText.parse! {}))",
                string(source),
                string(&self.label()),
                string(calls)
            ),
            Event::Key(target, chord) => {
                let edges = key_press(chord);
                let name = string(&edges[0].key);
                let [down, up] = edges.map(|key| {
                    let held = key.held;
                    format!("(.record \"KeyboardEvent\" [(.str {name}), (.bool {}), (.bool {}), (.bool {}), (.bool {}), (.str \"\"), (.bool false), (.bool false)])",
                        held.shift, held.ctrl, held.alt, held.meta)
                });
                format!(
                    "(.keyPress {} {name} {} {down} {up})",
                    string(target),
                    string(&self.label())
                )
            }
        }
    }
}

/// The literal of an `expect state` line as an observation value prints.
fn literal(e: &Expr) -> Option<String> {
    use crate::observe::{number, quote};
    Some(match e {
        Expr::Number(n, _) => number(*n),
        Expr::Unary(contract_syntax::UnOp::Neg, inner, _) => match inner.as_ref() {
            Expr::Number(n, _) => number(-*n),
            _ => return None,
        },
        Expr::Str(s, _) => quote(s),
        Expr::Bool(b, _) => b.to_string(),
        Expr::None(_) => "none".into(),
        Expr::List(items, _) if items.is_empty() => "[]".into(),
        _ => return None,
    })
}

/// Every `test` block of a corpus file, as a scripted case. A step the
/// differential run cannot deliver ends that block's prefix.
pub fn scripted(
    file: &str,
    source: &str,
    path: Option<&std::path::Path>,
) -> Result<Vec<Scripted>, String> {
    let tests = contract::tests(source).map_err(|e| format!("{file}: {e}"))?;
    tests
        .iter()
        .map(|t| test_case(file, source, path, t, None))
        .collect()
}

/// Validate every authored answer, including those after a host-only step.
pub(crate) fn check_answers(
    plan: &exact_plan::Plan,
    test: &contract_syntax::TestDecl,
) -> Result<(), String> {
    for step in &test.steps {
        if let Step::AnswerSource {
            source,
            value,
            span,
        } = step
        {
            crate::oracle::check_answer(plan, source, value)
                .map_err(|e| format!("{}:{}: test {:?}: {e}", span.line, span.col, test.name))?;
        }
    }
    Ok(())
}

/// One `test` block as a scripted case over the program `source`, which
/// may be another file's (an `app.test.contract` beside its
/// `app.contract`). Inputs include a following `land`; settles expand from
/// the runner's live tasks. `plan` reuses the caller's compilation when supplied.
pub fn test_case(
    file: &str,
    source: &str,
    path: Option<&std::path::Path>,
    t: &contract_syntax::TestDecl,
    plan: Option<&exact_plan::Plan>,
) -> Result<Scripted, String> {
    let mut items = Vec::new();
    let mut delivery = Delivery::default();
    let (mut epoch, mut zone, mut platform) = (None, None, None);
    let mut answers = Vec::new();
    let mut leading = true;
    let mut launch_steps = 0;
    for step in &t.steps {
        if leading {
            match step {
                Step::Epoch { value, .. } if value != "now" => {
                    epoch = Some(value.as_str());
                    launch_steps += 1;
                    continue;
                }
                Step::TimeZone { zone: value, .. } => {
                    zone = Some(value.as_str());
                    launch_steps += 1;
                    continue;
                }
                Step::Size { .. } => {
                    launch_steps += 1;
                    continue;
                }
                Step::PreferPlatform {
                    platform: value, ..
                } => {
                    platform = Some(
                        exact_runner::page::Platform::from_name(value)
                            .ok_or_else(|| format!("unknown platform `{value}`"))?,
                    );
                    launch_steps += 1;
                    continue;
                }
                Step::AnswerSource { source, value, .. } => {
                    answers.push((source.clone(), value.clone()));
                    launch_steps += 1;
                    continue;
                }
                _ => leading = false,
            }
        }
        let item = if matches!(step, Step::Clock { arg, .. } if arg == "settle") {
            Ok(Some(Item::Settle { span: step.span() }))
        } else {
            deliver(step)
        };
        let item = match item {
            Ok(item) => item,
            Err(why) => {
                delivery.stopped = Some((step.span(), step_kind(step), why));
                break;
            }
        };
        delivery.taken += 1;
        if let Some(item) = item {
            if matches!(item, Item::Event(_)) {
                delivery.events.push(step.span());
            }
            let input = matches!(&item, Item::Event(e) if e.is_input());
            items.push(item);
            if input {
                items.push(Item::Event(Event::InputLand));
                delivery.events.push(step.span());
            }
        }
    }
    let events = items
        .iter()
        .filter_map(|i| match i {
            Item::Event(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let mut launch = crate::launch::facts(epoch, zone)?;
    launch.platform = platform;
    let mut script = Scripted {
        case: Case {
            seed: None,
            name: format!("{file}: {}", t.name),
            source: source.to_string(),
            events,
            path: path.map(std::path::Path::to_path_buf),
            stored: false,
            prerendered: false,
            launch,
            answers,
        },
        items,
        delivery,
    };
    let compiled;
    let plan = match plan {
        Some(plan) => plan,
        None => {
            compiled = crate::compile(&script.case)?;
            &compiled
        }
    };
    check_answers(plan, t).map_err(|e| format!("{file}:{e}"))?;
    crate::settle::expand(&mut script, Some(plan))?;
    if let Some((span, kind, _)) = script.delivery.stopped.as_ref().filter(|(_, kind, _)| {
        matches!(
            kind.as_str(),
            "clock (mutation bound)" | "clock until (not met)" | KEY_DEFAULT
        )
    }) {
        script.delivery.taken = t
            .steps
            .iter()
            .take_while(|step| {
                step.span().line < span.line
                    || (kind == "clock (mutation bound)" && step.span().line == span.line)
            })
            .count()
            .saturating_sub(launch_steps);
    }
    Ok(script)
}

fn deliver(step: &Step) -> Result<Option<Item>, String> {
    if matches!(step, Step::FailSource { .. } | Step::PassSource { .. }) {
        return Err(
            "source failure is outside the synchronous Lean oracle (LLP 1109 D3); run on a host drive"
                .into(),
        );
    }
    if !delivered_kind(step.kind()) {
        return Err(format!(
            "{} is not delivered by the synchronous oracle",
            step_kind(step)
        ));
    }
    Ok(Some(match step {
        Step::Tap {
            target,
            form: contract_syntax::TapForm::Press,
            modifiers,
            at: None,
            ..
        } if modifiers.is_empty() => Item::Event(Event::Tap(target.clone())),
        Step::Type {
            target,
            text,
            append: false,
            ..
        } => Item::Event(Event::Type(target.clone(), text.clone())),
        Step::AnswerSource { source, value, .. } => {
            Item::Event(Event::Answer(source.clone(), value.clone()))
        }
        Step::Key {
            target,
            key,
            phase: None,
            duration: None,
            ..
        } => Item::Event(Event::Key(target.clone(), key.clone())),
        Step::Clock { arg, span } if arg.starts_with("until ") => until(arg, *span)?,
        Step::Clock { arg, .. } if arg == "data" => Item::Event(Event::Land),
        Step::Clock { arg, .. } => match arg.strip_prefix('+').map(str::parse::<f64>) {
            Some(Ok(ms)) if ms.is_finite() && ms >= 0.0 => Item::Event(Event::Clock(ms)),
            _ => return Err("only clock +ms, data, settle and until state are delivered".into()),
        },
        Step::ExpectState {
            name,
            comparison,
            value,
            ..
        } => {
            let contract_syntax::StateOperand::Literal(value) = value else {
                return Err(
                    "state path operands are not delivered by the synchronous oracle".into(),
                );
            };
            let values = if *comparison == contract_syntax::StateComparison::In {
                let Expr::List(values, _) = value else {
                    return Err("state membership needs literals".into());
                };
                values.iter().map(literal).collect::<Option<Vec<_>>>()
            } else {
                literal(value).map(|value| vec![value])
            };
            match values {
                Some(values) => Item::Expect(
                    Expect::State(name.clone(), *comparison, values),
                    step.span(),
                ),
                None => return Err(format!("expect state {name} needs a literal")),
            }
        }
        Step::ExpectText { target, value, .. } => {
            Item::Expect(Expect::Text(target.clone(), value.clone()), step.span())
        }
        Step::ExpectTree {
            target, present, ..
        } => Item::Expect(Expect::Tree(target.clone(), *present), step.span()),
        // The voice table is not in Lean (LLP 1096 D11): its commands
        // are, and those are compared; a step that reads the table is
        // the runner's tests' and conformance's.
        Step::ExpectSound { .. } => Item::Observe(step.span()),
        // Displayed wake-lock holders have no Lean oracle (LLP 1125 D11).
        Step::ExpectWakelock { .. } => Item::Observe(step.span()),
        // What a drag carries is the host's props, which Lean has no model of (LLP 1094.000 D10).
        Step::ExpectDrag { .. } => Item::Observe(step.span()),
        // A control's `disabled` and the focus are read from the host's tree (LLP 1116.010 D3), and a box from its
        // layout, which Lean has no model of.
        Step::ExpectDisabled { .. }
        | Step::ExpectFocused { .. }
        | Step::ExpectLayout { .. }
        | Step::ExpectSample { .. }
        | Step::ExpectScreenshot { .. } => Item::Observe(step.span()),
        // The media session is the host's (LLP 1098 D12): an assertion on
        // it has no oracle, and a test that only asserts it still runs.
        // Its `tap` form is not a press, so it reaches `other` and the
        // block stops at that step.
        Step::ExpectMediaSession { .. } | Step::ExpectMediaSessionAction { .. } => {
            Item::Observe(step.span())
        }
        other => {
            return Err(format!(
                "{} is not delivered by the synchronous oracle",
                step_kind(other)
            ))
        }
    }))
}

/// The kind of a key step whose default at its target is the host's: the
/// block stops there (`crate::settle::expand`).
pub(crate) const KEY_DEFAULT: &str = "type key (a control's default)";

fn until(arg: &str, span: contract_syntax::Span) -> Result<Item, String> {
    let (path, rest) = arg
        .strip_prefix("until state ")
        .and_then(|s| s.split_once(" == "))
        .ok_or("clock until needs a state path and a literal")?;
    let (literal, within) = rest
        .rsplit_once(" within ")
        .ok_or("clock until needs a bound")?;
    Ok(Item::Until {
        path: path.into(),
        literal: serde_json::from_str(literal).map_err(|e| e.to_string())?,
        within: within.parse::<u64>().map_err(|e| e.to_string())?,
        span,
    })
}

fn delivered_kind(kind: &str) -> bool {
    matches!(
        kind,
        "Tap"
            | "Type"
            | "AnswerSource"
            | "Key"
            | "Clock"
            | "ExpectState"
            | "ExpectText"
            | "ExpectTree"
            | "ExpectSound"
            | "ExpectWakelock"
            | "ExpectDrag"
            | "ExpectDisabled"
            | "ExpectFocused"
            | "ExpectLayout"
            | "ExpectSample"
            | "ExpectScreenshot"
            | "ExpectMediaSession"
            | "ExpectMediaSessionAction"
    )
}

/// The parser's kinds minus those delivered here; conditional forms are named separately.
pub(crate) fn undeliverable_kinds() -> String {
    Step::KINDS
        .iter()
        .filter(|kind| !delivered_kind(kind))
        .map(|kind| match *kind {
            "Size" => "size (after launch)".into(),
            "PreferPlatform" => "prefer platform (after launch)".into(),
            other => kind_name(other),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn kind_name(kind: &str) -> String {
    let mut out = String::new();
    for (i, c) in kind.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    if out == "key" {
        "type key".into()
    } else {
        out
    }
}

fn step_kind(step: &Step) -> String {
    match step {
        Step::Clock { arg, .. } => format!("clock {}", arg.split_whitespace().next().unwrap_or("")),
        // The oracle sends events to a node by id and has no layout or hit testing.
        Step::Tap { at: Some(_), .. } => "tap at a point".into(),
        Step::Tap {
            form, modifiers, ..
        } if *form != contract_syntax::TapForm::Press || !modifiers.is_empty() => {
            "tap (not a plain press)".into()
        }
        Step::Key {
            phase, duration, ..
        } if phase.is_some() || duration.is_some() => "type key (held)".into(),
        other => kind_name(other.kind()),
    }
}

/// Compare canonical observations with the same literal and numeric rules as the device driver.
pub(crate) fn state_holds(
    got: Option<&str>,
    comparison: contract_syntax::StateComparison,
    values: &[String],
) -> bool {
    use contract_syntax::StateComparison as C;
    // Numbers compare as numbers, as the device's `===` does: -0 equals 0, NaN nothing.
    let equal = |got: &str, value: &str| match (
        crate::property::number(got),
        crate::property::number(value),
    ) {
        (Some(got), Some(value)) => got == value,
        _ => got == value,
    };
    match comparison {
        C::NotEqual => {
            got.is_some_and(|got| values.first().is_some_and(|value| !equal(got, value)))
        }
        C::Equal | C::In => got.is_some_and(|got| values.iter().any(|value| equal(got, value))),
        C::AtLeast | C::AtMost => got
            .and_then(crate::property::number)
            .zip(
                values
                    .first()
                    .and_then(|value| crate::property::number(value)),
            )
            .is_some_and(|(got, bound)| {
                if comparison == C::AtLeast {
                    got >= bound
                } else {
                    got <= bound
                }
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "component App\n  state n = 0\n  action add\n    n = n + 1\n  view\n    button \"add\" testId=\"add\" press=add\n";

    #[test]
    fn state_equality_treats_signed_zeros_as_equal() {
        use crate::observe::number;
        use contract_syntax::StateComparison as C;
        let (zero, negative) = (number(0.0), number(-0.0));
        assert!(state_holds(Some(&negative), C::Equal, &[zero.clone()]));
        assert!(state_holds(Some(&zero), C::In, &[negative.clone()]));
        assert!(!state_holds(Some(&negative), C::NotEqual, &[zero]));
        assert!(!state_holds(
            Some(&number(f64::NAN)),
            C::Equal,
            &[number(f64::NAN)]
        ));
    }

    #[test]
    fn land_printers_use_the_semantics_label() {
        assert_eq!(Event::Land.label(), "land");
        assert_eq!(Event::Land.lean(""), "(.land)");
        assert_eq!(Event::InputLand.label(), Event::Land.label());
        assert_eq!(Event::InputLand.lean(""), Event::Land.lean(""));
        // The corpus runs this term and compares the resulting label byte for byte.
        let s = scripted(
            "label",
            &format!("{APP}\ntest \"land\"\n  clock data\n"),
            None,
        )
        .unwrap()
        .remove(0);
        let plan = crate::compile(&s.case).unwrap();
        let (lines, _) = crate::observe::run(
            plan.clone(),
            crate::oracle::Oracle::for_case(&plan, &s.case),
            &s.case.events,
        );
        assert_eq!(crate::chunks(&lines)[1][0], "== land");
    }

    #[test]
    fn synchronous_clocks_keep_expectations_and_stop_at_the_first_unsupported_step() {
        let source = format!("{APP}\ntest \"prefix\"\n  clock data\n  tap \"add\"\n  clock settle\n  expect state n == 1\n  reload\n  tap \"add\"\n  expect state n == 2\n");
        let scripts = scripted("app.test.contract", &source, None).unwrap();
        let s = &scripts[0];
        assert_eq!(
            s.case.events,
            [
                Event::Land,
                Event::Tap("add".into()),
                Event::InputLand,
                Event::Clock(0.0)
            ]
        );
        assert_eq!(s.delivery.taken, 4);
        assert_eq!(s.delivery.settle_events, Some(1));
        let (span, kind, _) = s.delivery.stopped.as_ref().unwrap();
        assert_eq!((span.line, span.col, kind.as_str()), (13, 3, "reload"));
        assert_eq!(
            s.delivery.events.iter().map(|s| s.line).collect::<Vec<_>>(),
            [9, 10, 10, 11]
        );
        crate::expectations(s).unwrap();
        let source = source.replace("expect state n == 1", "expect state n == 7");
        assert!(
            crate::expectations(&scripted("app.test.contract", &source, None).unwrap()[0]).is_err()
        );
    }

    #[test]
    fn undeliverable_steps_keep_their_kind_and_location() {
        for (step, kind) in [
            ("request GET \"/items\"", "request"),
            ("fail fetch \"https://example.test\"", "fail fetch"),
            ("pass fetch \"https://example.test\"", "pass fetch"),
            ("back", "back"),
            ("close", "close"),
            ("type \"add\" key \"Enter\" down", "type key (held)"),
            ("tap \"add\" hover", "tap (not a plain press)"),
            ("tap \"add\" at 4 2", "tap at a point"),
            ("tap \"add\" contextmenu at 4 2", "tap at a point"),
            ("tap \"add\" dblclick at 4 2", "tap at a point"),
            (
                "tap \"add\" drag 0 -40 mouse hold 300 during \"expect state n >= 1\"",
                "drag",
            ),
            ("pick \"file\" cancel", "pick"),
            ("resize 800x600", "resize"),
            ("prefer color-scheme dark", "prefer"),
        ] {
            let source = format!("{APP}\ntest \"stops\"\n  {step}\n  tap \"add\"\n");
            let s = scripted("test", &source, None).unwrap().remove(0);
            assert_eq!(s.delivery.taken, 0, "{step}");
            assert!(s.case.events.is_empty(), "{step}");
            assert_eq!(s.delivery.stopped.as_ref().unwrap().1, kind, "{step}");
        }
    }
    #[test]
    fn fixed_launch_facts_precede_the_delivered_prefix() {
        let source = format!("{APP}\nepoch \"2026-10-22T18:00:00Z\"\ntime-zone \"America/Los_Angeles\"\ntest \"fixed\"\n  size 800x600\n  clock settle\n  clock until state n == 1 within 100\n");
        let s = scripted("launch", &source, None).unwrap().remove(0);
        assert_eq!(s.case.launch.time.unwrap().epoch_at_zero, 1792692000000.0);
        assert_eq!(s.case.launch.time.unwrap().utc_offset, -420.0);
        assert_eq!(s.delivery.settle_events, Some(1));
        assert_eq!(s.delivery.taken, 1);
        assert_eq!(s.delivery.stopped.unwrap().1, "clock until (not met)");
    }

    #[test]
    fn leading_size_has_no_event_and_a_later_resize_stops() {
        let source = format!("{APP}\ntest \"launch\"\n  size 800x600\n  tap \"add\"\n  expect state n == 1\ntest \"resize\"\n  tap \"add\"\n  resize 900x700\n  tap \"add\"\n");
        let scripts = scripted("size", &source, None).unwrap();
        let launch = &scripts[0];
        assert_eq!(launch.delivery.taken, 2);
        assert!(launch.delivery.stopped.is_none());
        assert_eq!(
            launch.case.events,
            [Event::Tap("add".into()), Event::InputLand]
        );
        crate::expectations(launch).unwrap();
        let resize = &scripts[1];
        assert_eq!(resize.delivery.taken, 1);
        assert_eq!(resize.delivery.stopped.as_ref().unwrap().1, "resize");
        assert_eq!(resize.case.events, launch.case.events);
        let error = scripted(
            "size",
            &source.replace("resize 900x700", "size 900x700"),
            None,
        )
        .unwrap_err();
        assert!(error.contains("`size` leads a test's steps"));
    }

    #[test]
    fn until_met_after_then_continues_and_records_its_origin() {
        let source = "shape Ack\n  ok: bool\ncomponent App\n  state screen = \"lock\"\n  state ticks = 0\n  mutation saved as shape Ack then open\n  action start\n    send saved = save()\n  action open\n    screen = \"home\"\n  action tick\n    ticks = ticks + 1\n  task later mount\n    after(100, tick)\n  view\n    button \"start\" testId=\"start\" press=start\ntest \"met\"\n  tap \"start\"\n  clock until state screen == \"home\" within 1000\n  expect state screen == \"home\"\n  expect state ticks == 0\n";
        let s = scripted("until", source, None).unwrap().remove(0);
        assert!(s.delivery.stopped.is_none());
        assert_eq!(s.delivery.until_met, 1);
        assert_eq!(s.delivery.taken, 4);
        assert_eq!(s.case.events.last(), Some(&Event::Land));
        assert_eq!(s.delivery.events.last().unwrap().line, 19);
        crate::expectations(&s).unwrap();
        let text = std::fs::read_to_string(s.delivery.expansion.unwrap()).unwrap();
        assert!(text.ends_with("# clock until state screen == \"home\" within 1000\nland"));
    }

    #[test]
    fn until_not_met_stops_without_firing_a_timer_or_checking_later_expectations() {
        let source = "component App\n  state screen = \"lock\"\n  action open\n    screen = \"home\"\n  task later mount\n    after(1, open)\n  view\n    text screen\ntest \"not met\"\n  clock until state screen == \"home\" within 1000\n  expect state screen == \"home\"\n  clock +1\n  reload\n";
        let s = scripted("until", source, None).unwrap().remove(0);
        assert_eq!(s.case.events, [Event::Land]);
        assert_eq!(s.delivery.taken, 0);
        assert_eq!(s.delivery.until_met, 0);
        assert_eq!(s.delivery.mutation_events, 0);
        let (span, kind, why) = s.delivery.stopped.as_ref().unwrap();
        assert_eq!(span.line, 10);
        assert_eq!(kind, "clock until (not met)");
        assert_eq!(
            why,
            "clock until: screen is \"lock\", not \"home\"; no answer is pending in this world"
        );
        crate::expectations(&s).unwrap();
    }

    #[test]
    fn until_missing_field_and_index_paths_land_then_stop() {
        for path in ["session.phase", "rows.0"] {
            let source = format!("{APP}\ntest \"field\"\n  clock data\n  clock until state {path} == \"ready\" within 100\n  tap \"add\"\n");
            let s = scripted("until", &source, None).unwrap().remove(0);
            assert_eq!(s.delivery.taken, 1);
            assert_eq!(s.case.events, [Event::Land, Event::Land]);
            assert_eq!(
                s.delivery.stopped.as_ref().unwrap().1,
                "clock until (not met)"
            );
            assert!(s
                .delivery
                .stopped
                .as_ref()
                .unwrap()
                .2
                .contains("<not printed>"));
        }
    }

    #[test]
    fn until_reads_scalar_literals_in_the_observations_format() {
        for (initial, literal) in [
            ("0", "0"),
            ("-1.5", "-1.5"),
            ("true", "true"),
            ("false", "false"),
            ("none", "null"),
            (r#""a == b within 5""#, r#""a == b within 5""#),
        ] {
            let writer = if initial == "none" {
                "  action fill\n    value = some(0)\n"
            } else {
                ""
            };
            let source = format!("component App\n  state value = {initial}\n{writer}  derive copy = true\n  view\n    text \"ok\"\ntest \"literal\"\n  clock until state value == {literal} within 10\n  clock until state copy == true within 10\n");
            let s = scripted("until", &source, None).unwrap().remove(0);
            assert!(s.delivery.stopped.is_none(), "{literal}");
            assert_eq!(s.delivery.until_met, 2);
            assert_eq!(s.case.events, [Event::Land, Event::Land]);
        }
    }
}
