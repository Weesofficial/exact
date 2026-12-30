use super::*;

/// Why an answer with these console lines is not delivered.
fn answered(kept: &Disclosure, answer: &str, console: &[&str]) -> Option<String> {
    let answer = Value::list(vec![Value::some(Value::str(answer))]).to_bytes();
    let console: Vec<_> = console.iter().map(|line| (*line).to_owned()).collect();
    kept.refuse(Ok((&answer, &console))).map(why)
}

fn why(fault: RuntimeFault) -> String {
    match fault {
        RuntimeFault::RuntimeError { detail, .. } => detail,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_string_leaf_of_a_json_value_is_found_in_the_answer() {
    let kept = Disclosure::default();
    kept.record(
        "totp.entries",
        r#"[{"issuer":"Example","key":"JBSWY3DPEHPK3PXP"}]"#,
    );
    let why = answered(&kept, "code for JBSWY3DPEHPK3PXP", &[]).unwrap();
    assert!(
        why.contains("the answer") && why.contains("`totp.entries`"),
        "{why}"
    );
    assert!(
        why.contains("`[0].key`") && !why.contains("JBSWY3DP"),
        "{why}"
    );
    assert_eq!(answered(&kept, "Example", &[]), None);
}

/// Some values keep a secret as a key, such as a recovery code beside whether it was used.
#[test]
fn a_key_of_a_json_object_is_found_and_never_shown() {
    let kept = Disclosure::default();
    kept.record(
        "recovery.codes",
        r#"[{"JBSWY3DPEHPK3PXP":{"note":"used on Friday"},"short":true}]"#,
    );
    for (answer, at) in [
        ("code JBSWY3DPEHPK3PXP", "`[0].*`"),
        ("used on Friday", "`[0].*.note`"),
    ] {
        let why = answered(&kept, answer, &[]).unwrap();
        assert!(why.contains(at) && !why.contains("JBSWY3DP"), "{why}");
    }
    assert_eq!(answered(&kept, "short note", &[]), None);
}

#[test]
fn a_quoted_copy_is_found_in_a_console_line_and_a_failure() {
    let kept = Disclosure::default();
    let pem = "-----BEGIN KEY-----\nMIIBVgIBADANBg\n-----END KEY-----";
    kept.record("auth.key", pem);
    let quoted = format!("loaded {}", serde_json::to_string(pem).unwrap());
    let shown = answered(&kept, "ok", &[&quoted]).unwrap();
    assert!(
        shown.contains("a console line") && !shown.contains("MIIB"),
        "{shown}"
    );
    let thrown = RuntimeFault::runtime_error(format!("bad key {pem}"));
    let thrown = kept.refuse(Err(&thrown)).map(why).unwrap();
    assert!(thrown.contains("a failure detail"), "{thrown}");
    kept.clear();
    assert_eq!(answered(&kept, pem, &[]), None);
}

/// The kept text itself holds each of its strings as JSON escapes it.
#[test]
fn the_kept_text_is_found_in_the_answer_whatever_its_strings_escape() {
    let kept = Disclosure::default();
    let entries = serde_json::to_string(&["-----BEGIN KEY-----\nMIIB\u{8}\u{c}"]).unwrap();
    kept.record("auth.keys", &entries);
    let why = answered(&kept, &entries, &[]).unwrap();
    assert!(why.contains("the answer"), "{why}");
}

#[test]
fn a_value_that_is_one_long_number_is_found() {
    let kept = Disclosure::default();
    kept.record("recovery.code", "4929184400127731");
    let why = answered(&kept, "code 4929184400127731", &[]).unwrap();
    assert!(why.contains("`recovery.code`"), "{why}");
}

#[test]
fn short_values_and_numbers_and_booleans_in_json_are_not_found() {
    let kept = Disclosure::default();
    kept.record("pin", "123456");
    kept.record("flags", r#"{"on":true,"count":12345678,"tag":"short"}"#);
    let answer = "123456 12345678 true short";
    assert_eq!(answered(&kept, answer, &["123456"]), None);
}

#[test]
fn an_answer_that_cannot_be_read_is_refused_once_a_call_used_a_secret() {
    let kept = Disclosure::default();
    assert!(kept.refuse(Ok((b"\xff", &[]))).is_none());
    kept.record("totp.entries", "JBSWY3DPEHPK3PXP");
    let why = kept.refuse(Ok((b"\xff", &[]))).map(why).unwrap();
    assert!(why.contains("the answer"), "{why}");
}

/// An actor renews its token for as long as the app runs, and one turn can renew it often.
#[test]
fn the_last_eight_values_of_each_name_are_found() {
    let kept = Disclosure::default();
    kept.record("other", "another-token");
    for n in 0..8 {
        kept.record("session.refresh", &format!("refresh-token-{n}"));
    }
    // A value that is read again counts once, as the newest.
    kept.record("session.refresh", "refresh-token-0");
    kept.record("session.refresh", "refresh-token-8");
    assert_eq!(answered(&kept, "refresh-token-1", &[]), None);
    for value in ["another-token", "refresh-token-0", "refresh-token-2"] {
        assert!(answered(&kept, value, &[]).is_some(), "{value}");
    }
    assert_eq!(kept.0.lock().unwrap().len(), 9);
}

#[test]
fn values_with_nothing_to_find_take_no_place() {
    let kept = Disclosure::default();
    kept.record("session.refresh", "refresh-token-0");
    for n in 0..100 {
        kept.record("session.refresh", &n.to_string());
        kept.record("session.refresh", &format!(r#"{{"on":true,"count":{n}}}"#));
        kept.record(&format!("pin.{n}"), "1234");
    }
    let thrown = RuntimeFault::runtime_error("refused refresh-token-0");
    let thrown = kept.refuse(Err(&thrown)).map(why).unwrap();
    assert!(
        thrown.contains("a failure detail") && !thrown.contains("refresh-token-0"),
        "{thrown}"
    );
    assert_eq!(kept.0.lock().unwrap().len(), 1);
}
