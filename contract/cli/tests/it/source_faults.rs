//! Source-boundary failure injection (`fail source` / `pass source`, #2294 Phase 1).

use crate::source::{boxed, Source};
use contract_syntax::Step;
use exact_kernel::Kernel;
use exact_runner::time::{launching_with, Launch};
use exact_runner::{agent, DataError, DataSource, Runner, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

struct CountingSource {
    calls: Arc<AtomicUsize>,
}

impl DataSource for CountingSource {
    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match source {
            "loadItems" => Ok(Value::record(vec![Value::str(&format!(
                "ok:{}",
                args.first()
                    .and_then(|v| v
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| v.as_number().map(|n| n.to_string())))
                    .unwrap_or_default()
            ))])),
            "saveItem" => Ok(Value::record(vec![Value::str("saved")])),
            other => Err(DataError::Unavailable(format!("unknown source {other}"))),
        }
    }
}

fn text(r: &Runner<Source>, id: &str) -> String {
    let key = r.kernel().find_by_test_id(id)[0];
    let node = r.kernel().node_by_key(key).unwrap();
    node.props
        .str(exact_kernel::PropId::Text)
        .unwrap_or("")
        .to_string()
}

fn press(r: &mut Runner<Source>, id: &str) {
    let key = r.kernel().find_by_test_id(id)[0];
    let vid = r.kernel().node_by_key(key).unwrap().id;
    r.dispatch(vid, exact_runner::Event::Press).unwrap();
}

#[test]
fn fail_and_pass_source_parse_serialize_merge_and_validate() {
    let tests_src = "\
fail source loadItems \"file default\"

test \"inherits file default\"
  pass source loadItems

test \"overrides file default and accepts mid-test\"
  fail source loadItems \"override\" times 2
  tap \"retry\"
  fail source \"saveItem\" times 1
  pass source \"saveItem\"
";
    let parsed = contract::tests(tests_src).unwrap();
    assert!(matches!(
        &parsed[0].steps[0],
        Step::FailSource { source, message, times: None, .. }
            if source == "loadItems" && message.as_deref() == Some("file default")
    ));
    assert!(matches!(
        &parsed[0].steps[1],
        Step::PassSource { source, .. } if source == "loadItems"
    ));
    assert!(matches!(
        &parsed[1].steps[0],
        Step::FailSource { source, message, times: Some(2), .. }
            if source == "loadItems" && message.as_deref() == Some("override")
    ));
    assert!(matches!(
        &parsed[1].steps[2],
        Step::FailSource { source, message: None, times: Some(1), .. }
            if source == "saveItem"
    ));

    let json = contract::tests_json(&parsed);
    assert!(
        json.contains(
            "{\"op\":\"fail-source\",\"source\":\"loadItems\",\"message\":\"override\",\"times\":2,\"line\":7}"
        ),
        "{json}"
    );
    assert!(
        json.contains("{\"op\":\"pass-source\",\"source\":\"saveItem\",\"line\":10}"),
        "{json}"
    );

    // Duplicate launch `fail source` for the same source is refused.
    let dup = contract::tests(
        "test \"dup\"\n  fail source loadItems\n  fail source loadItems \"again\"\n",
    )
    .unwrap_err();
    assert_eq!(dup.span.line, 3);

    // `times 0` is refused.
    let zero = contract::tests("test \"zero\"\n  fail source loadItems times 0\n").unwrap_err();
    assert_eq!(zero.span.line, 2);

    // Compile-time validation against an app plan refuses unknown and runner-owned sources.
    let app = "\
shape Line
  text: string

component App
  state rev = \"a\"
  resource items = loadItems(rev) as shape Line else empty(text=\"fallback\")
  mutation save as shape Line
  action run
    send save = saveItem(\"x\")
  view
    column
      text items.text testId=\"items\"
      button \"Save\" press=run testId=\"save\"
";
    let dir = crate::scratch::Scratch::new("exact-source-faults-test");
    let app_path = dir.join("app.contract");
    std::fs::write(&app_path, app).unwrap();
    let plan = contract::compile_path(&app_path).unwrap();

    // Known resource source and mutation source pass validation.
    let ok_file = contract_syntax::parse(
        "test \"ok\"\n  fail source loadItems \"boom\" times 1\n  fail source saveItem\n  pass source saveItem\n",
    )
    .unwrap();
    contract::check_test_substitutes(&app_path, &ok_file, Some(&plan)).unwrap();

    // Unknown source fails naming declared sources.
    let unknown_file =
        contract_syntax::parse("test \"bad\"\n  fail source missingSource\n").unwrap();
    let errs = contract::check_test_substitutes(&app_path, &unknown_file, Some(&plan)).unwrap_err();
    assert!(
        errs[0].message.contains("unknown source `missingSource`")
            && errs[0].message.contains("loadItems")
            && errs[0].message.contains("saveItem"),
        "{errs:?}"
    );

    // Runner-owned source is refused.
    let owned_file = contract_syntax::parse("test \"owned\"\n  fail source exactPage\n").unwrap();
    let errs = contract::check_test_substitutes(&app_path, &owned_file, Some(&plan)).unwrap_err();
    assert!(errs[0].message.contains("runner-owned source"), "{errs:?}");
}

#[test]
fn source_fault_fails_resource_and_mutation_with_placeholder_times_pass_and_reload() {
    let app = "\
shape Line
  text: string

component App
  state rev = 1
  resource items = loadItems(rev) as shape Line else empty(text=\"placeholder\")
  mutation save as shape Line
  action next
    rev = rev + 1
  action doSave
    send save = saveItem(rev)
  view
    column
      text items.text testId=\"items\"
      text match failure(items) { case some(f) => f.code + \":\" + f.message, case none => \"ok\" } testId=\"err\"
      text match failure(save) { case some(f) => f.code + \":\" + f.message, case none => \"save-ok\" } testId=\"mut-err\"
      button \"Next\" press=next testId=\"next\"
      button \"Save\" press=doSave testId=\"save\"
";
    let plan = contract::compile(app).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));

    // Launch-time `fail source loadItems "disk full" times 1` fails first read without calling DataSource.
    let launch_spec = "loadItems\t1\t1\t0\t1\t{\"source\":true,\"message\":\"disk full\"}";
    let mut r = launching_with(
        Launch {
            faults: Some(launch_spec.to_string()),
            ..Launch::NONE
        },
        || {
            Runner::boot(
                plan.clone(),
                boxed(CountingSource {
                    calls: calls.clone(),
                }),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
        },
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(text(&r, "items"), "placeholder");
    assert_eq!(text(&r, "err"), "error:disk full");
    let st = agent::handle(&r, r#"{"op":"state"}"#);
    assert!(st.contains("\"failed\":{\"items\":\"disk full\"}"), "{st}");
    assert!(
        st.contains("\"prefix\":\"loadItems\",\"family\":\"source\",\"message\":\"disk full\",\"times\":1,\"left\":0,\"hits\":1,\"armed\":true,\"failureHits\":1"),
        "{st}"
    );

    // `times 1` is now spent: changing arguments calls DataSource and recovers.
    press(&mut r, "next");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(text(&r, "items"), "ok:2");
    assert_eq!(text(&r, "err"), "ok");

    // Mid-test `fail source` retains prior settled value and exposes error state.
    let arm_res = agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"failSource":"loadItems","message":"offline db"}}"#,
    );
    assert!(!arm_res.contains("\"error\""), "{arm_res}");
    press(&mut r, "next");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "DataSource was bypassed");
    assert_eq!(text(&r, "items"), "ok:2", "prior settled value retained");
    assert_eq!(text(&r, "err"), "error:offline db");

    // `pass source` disarms while keeping hits.
    let pass_res = agent::handle(&r, r#"{"op":"prefer","faults":{"passSource":"loadItems"}}"#);
    assert!(pass_res.contains("\"armed\":false"), "{pass_res}");
    assert!(pass_res.contains("\"hits\":1"), "{pass_res}");
    press(&mut r, "next");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(text(&r, "items"), "ok:4");
    assert_eq!(text(&r, "err"), "ok");

    // Mid-test `fail source` on mutation records failure without poisoning or calling DataSource.
    let arm_mut = agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"failSource":"saveItem","message":"read-only","times":1}}"#,
    );
    assert!(!arm_mut.contains("\"error\""), "{arm_mut}");
    press(&mut r, "save");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(text(&r, "mut-err"), "error:read-only");
    let st = agent::handle(&r, r#"{"op":"state"}"#);
    assert!(
        st.contains(
            "\"mutationFailures\":{\"save\":{\"code\":\"error\",\"message\":\"read-only\"}}"
        ),
        "{st}"
    );

    // Next save passes (`times: 1` spent) and clears failure.
    press(&mut r, "save");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(text(&r, "mut-err"), "save-ok");

    // Re-arming and carrying across reload (`Runner::boot_carrying`) keeps the armed source fault active.
    agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"failSource":"loadItems","message":"after reload"}}"#,
    );
    let carried = r.carry();
    let calls_before = calls.load(Ordering::SeqCst);
    let mut reloaded = Runner::boot_carrying(
        plan,
        boxed(CountingSource {
            calls: calls.clone(),
        }),
        Kernel::with_monospace(),
        &carried,
        Default::default(),
        "/",
    )
    .unwrap();
    press(&mut reloaded, "next");
    assert_eq!(calls.load(Ordering::SeqCst), calls_before);
    assert_eq!(text(&reloaded, "err"), "error:after reload");
}

#[test]
fn source_fault_without_placeholder_uses_zero_retains_prior_and_refuses_failed_fallback_source() {
    let app = "\
shape Line
  text: string

component App
  state rev = \"v1\"
  resource items = loadItems(rev) as shape Line
  action next
    rev = \"v2\"
  view
    column
      text items.text testId=\"items\"
      text match failure(items) { case some(f) => f.message, case none => \"ok\" } testId=\"err\"
      button \"Next\" press=next testId=\"next\"
";
    let plan = contract::compile(app).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));

    // At launch with no `else`, falls back to the shape's zero (`""`) and records failure.
    let launch_spec = "loadItems\t-\t-\t0\t1\t{\"source\":true,\"message\":\"no fallback\"}";
    let zero_boot = launching_with(
        Launch {
            faults: Some(launch_spec.to_string()),
            ..Launch::NONE
        },
        || {
            Runner::boot(
                plan.clone(),
                boxed(CountingSource {
                    calls: calls.clone(),
                }),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
        },
    )
    .unwrap();
    assert_eq!(text(&zero_boot, "items"), "");
    assert_eq!(text(&zero_boot, "err"), "no fallback");
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // Without launch fault, boots with `ok:v1`; mid-test `fail source` retains `ok:v1` and sets `failed(items)`.
    let mut r = Runner::boot(
        plan,
        boxed(CountingSource {
            calls: calls.clone(),
        }),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(text(&r, "items"), "ok:v1");
    agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"failSource":"loadItems","message":"later boom"}}"#,
    );
    press(&mut r, "next");
    assert_eq!(text(&r, "items"), "ok:v1");
    assert_eq!(text(&r, "err"), "later boom");

    // When a declared `else fallback()` placeholder source itself is faulted, boot commit is refused.
    let fallback_app = "\
shape Line
  text: string

component App
  resource items = loadItems(\"v1\") as shape Line else saveItem()
  view
    text items.text testId=\"items\"
";
    let fb_plan = contract::compile(fallback_app).unwrap();
    let fb_spec = "saveItem\t-\t-\t0\t1\t{\"source\":true,\"message\":\"fallback broken\"}";
    let err = launching_with(
        Launch {
            faults: Some(fb_spec.to_string()),
            ..Launch::NONE
        },
        || {
            Runner::boot(
                fb_plan,
                boxed(CountingSource {
                    calls: calls.clone(),
                }),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
        },
    )
    .err()
    .expect("faulted placeholder source must refuse boot");
    assert!(format!("{err:?}").contains("fallback broken"), "{err:?}");
}

#[test]
fn answer_source_answers_boot_and_mid_test_without_failure_hits() {
    let app = "\
shape Pairing
  phase: string
  code: option<string>

component App
  resource pairing = readPairing() as shape Pairing
  view
    column
      text pairing.phase testId=\"phase\"
      text (match pairing.code { case some(v) => v, case none => \"none\" }) testId=\"code\"
";
    let plan = contract::compile(app).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let launch_spec = "readPairing\t-\t-\t0\t1\t{\"source\":true,\"answer\":{\"phase\":\"idle\"}}";
    let mut r = launching_with(
        Launch {
            faults: Some(launch_spec.to_string()),
            ..Launch::NONE
        },
        || {
            Runner::boot(
                plan,
                boxed(CountingSource {
                    calls: calls.clone(),
                }),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
        },
    )
    .unwrap();
    assert_eq!(text(&r, "phase"), "idle");
    assert_eq!(text(&r, "code"), "none");
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // Unknown source or bad shape is refused before mutating the table.
    let bad = agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"answerSource":"nope","value":{"phase":"x"}}}"#,
    );
    assert!(bad.contains("no source `nope`"), "{bad}");
    let bad_shape = agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"answerSource":"readPairing","value":{"extra":1}}}"#,
    );
    assert!(bad_shape.contains("not in the shape"), "{bad_shape}");

    // Mid-test `answer source` updates live resources via `land_then` with 0 failureHits.
    let ok = agent::handle(
        &r,
        r#"{"op":"prefer","faults":{"answerSource":"readPairing","value":{"phase":"code","code":"123456"}}}"#,
    );
    assert!(!ok.contains("\"error\""), "{ok}");
    let advanced = r.land_then();
    assert!(advanced.error.is_none(), "{:?}", advanced.error);
    assert_eq!(text(&r, "phase"), "code");
    assert_eq!(text(&r, "code"), "123456");
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let state: serde_json::Value =
        serde_json::from_str(&agent::handle(&r, r#"{"op":"state"}"#)).unwrap();
    assert_eq!(state["faults"][0]["failureHits"], 0);
    assert_eq!(state["faults"][0]["hasAnswer"], true);
}
