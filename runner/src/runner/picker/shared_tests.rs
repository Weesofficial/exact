use super::*;

#[test]
fn share_copy_measures_bytes_and_drops_a_source_that_grows_past_the_cap() {
    let dir = crate::TempDir(
        std::env::temp_dir().join(format!("exact-share-copy-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.txt");
    std::fs::write(&source, b"hello").unwrap();
    let target = ShareTarget::from_json(
        &serde_json::json!({"action":"/", "params":{"files":[{"name":"files","accept":"*/*"}]}}),
    )
    .unwrap();
    let pending = || {
        Pending::from_json(
            &serde_json::json!({"files":[{"path":source,"name":"source.txt","size":1}]}),
            None,
        )
        .unwrap()
    };
    let mut claims = Claims::new(5.0);
    let mut small = claims.claim(&target, pending());
    let copied = small.copy(&dir.join("small"), false);
    assert_eq!(copied[0].1.files[0].size, 5.0);
    let mut grown = claims.claim(&target, pending());
    std::fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(FILE_CAP + 1)
        .unwrap();
    let copied = grown.copy(&dir.join("large"), false);
    assert!(copied[0].1.files.is_empty());
    assert_eq!(copied[0].1.dropped, 1);
    assert_eq!(std::fs::read_dir(dir.join("large")).unwrap().count(), 0);
    assert!(source.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn copy_checked_keeps_sources_and_errors_on_destination_failure() {
    let dir = crate::TempDir(
        std::env::temp_dir().join(format!("exact-share-copy-checked-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("1.txt");
    std::fs::write(&source, b"keep me").unwrap();
    let target = ShareTarget::from_json(&serde_json::json!({
        "action": "/",
        "params": { "files": [{ "name": "files", "accept": "*/*" }] }
    }))
    .unwrap();
    let make_pending = || {
        Pending::from_json(
            &serde_json::json!({"v": 1, "files": [{"file": "1.txt", "name": "note.txt"}]}),
            Some(&dir),
        )
        .unwrap()
    };
    let mut claims = Claims::new(11.0);
    let blocked = dir.join("blocked");
    std::fs::write(&blocked, b"not a dir").unwrap();
    let failed = claims.claim(&target, make_pending());
    assert!(failed.copy_checked(&blocked).is_err());
    assert!(source.exists());

    let dest = dir.join("shared");
    let ok = claims.claim(&target, make_pending());
    let (landed, created) = ok.copy_checked(&dest).unwrap();
    assert_eq!(landed[0].1.files.len(), 1);
    assert_eq!(landed[0].1.dropped, 0);
    assert_eq!(created.len(), 1);
    assert!(source.exists());
    let (landed_again, created_again) = ok.copy_checked(&dest).unwrap();
    assert_eq!(landed_again[0].1.files.len(), 1);
    assert_ne!(
        landed[0].1.files[0].path, landed_again[0].1.files[0].path,
        "EEXIST must allocate a sibling filename instead of overwriting or failing"
    );
    assert_eq!(std::fs::read(&created[0]).unwrap(), b"keep me");
    assert_eq!(std::fs::read(&created_again[0]).unwrap(), b"keep me");

    let source2 = dir.join("2.txt");
    std::fs::write(&source2, b"second").unwrap();
    let mut multi_claims = Claims::new(12.0);
    let multi_pending = Pending::from_json(
        &serde_json::json!({
            "v": 1,
            "files": [
                { "file": "1.txt", "name": "a.txt", "type": "text/plain", "member": "files" },
                { "file": "2.txt", "name": "b.txt", "type": "text/plain", "member": "files" }
            ],
            "dropped": {}
        }),
        Some(&dir),
    )
    .unwrap();
    let multi = multi_claims.claim_checked(&target, multi_pending).unwrap();
    let multi_dest = dir.join("shared-multi");
    std::fs::create_dir_all(&multi_dest).unwrap();
    let dest1 = multi_dest.join(multi.copies[0].1[0].1.path.trim_start_matches(SHARED));
    let symlink_target = dir.join("real.txt");
    std::fs::write(&symlink_target, b"real").unwrap();
    std::fs::remove_file(&source2).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&symlink_target, &source2).unwrap();
    #[cfg(not(unix))]
    std::fs::create_dir_all(&source2).unwrap();
    let err = multi.copy_checked(&multi_dest).unwrap_err();
    assert!(err.contains("could not land"), "{err}");
    assert!(!dest1.exists(), "partial copy 1 must be rolled back");
    assert!(source.exists() && symlink_target.exists());
    let _ = std::fs::remove_file(&source2);
    let _ = std::fs::remove_dir_all(&source2);

    let before_files = multi_claims.files;
    let before_tokens = multi_claims.tokens;
    let subdir = dir.join("subdir");
    std::fs::create_dir_all(&subdir).unwrap();
    let bad_dir = Pending::from_json(
        &serde_json::json!({
            "v": 1,
            "files": [
                { "file": "1.txt", "name": "a.txt", "type": "text/plain", "member": "files" },
                { "file": "subdir", "name": "sub", "type": "application/octet-stream", "member": "files", "size": 10 }
            ],
            "dropped": {}
        }),
        Some(&dir),
    )
    .unwrap();
    assert!(multi_claims.claim_checked(&target, bad_dir).is_err());
    assert_eq!(multi_claims.files, before_files);
    assert_eq!(multi_claims.tokens, before_tokens);

    let bad_dropped = Pending::from_json(
        &serde_json::json!({
            "v": 1,
            "files": [{ "file": "1.txt", "name": "a.txt", "type": "text/plain", "member": "files" }],
            "dropped": { "files": 10000 }
        }),
        Some(&dir),
    )
    .unwrap();
    assert!(multi_claims.claim_checked(&target, bad_dropped).is_err());
    assert_eq!(multi_claims.files, before_files);
    assert_eq!(multi_claims.tokens, before_tokens);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tokens_are_the_seeds_and_never_repeat_in_a_launch() {
    let a: Vec<String> = (0..50).map(|n| token(7.0, n)).collect();
    assert!(a.iter().all(|t| is_token(t)));
    assert_eq!(a, (0..50).map(|n| token(7.0, n)).collect::<Vec<_>>());
    assert_eq!(
        a.iter().collect::<std::collections::BTreeSet<_>>().len(),
        50
    );
    assert_ne!(token(7.0, 0), token(8.0, 0));
}

#[test]
fn a_share_is_one_location_with_its_members_named_by_the_app() {
    let target = ShareTarget {
        action: "/share".into(),
        title: Some("t".into()),
        text: Some("body".into()),
        url: None,
        files: vec![("files".into(), vec!["text/plain".into()])],
        claim_acknowledged: false,
    };
    let share = Incoming {
        title: Some("A & B".into()),
        text: Some("hi there".into()),
        url: Some("https://x.test/a?b=c".into()),
        members: vec!["files".into()],
    };
    let at = location(&target, &share, |_| "TOKEN0000000".into());
    assert_eq!(
        at,
        "/share?t=A+%26+B&body=hi+there%0Ahttps%3A%2F%2Fx.test%2Fa%3Fb%3Dc&files=TOKEN0000000"
    );
    let bare = location(&target, &Incoming::default(), |_| unreachable!());
    assert_eq!(bare, "/share");
    assert_eq!(
        shared_path(3.0, 2, "../../etc/notes.TXT"),
        "app:/tmp/shared/3-2.txt"
    );
}

#[test]
fn a_shares_members_replace_the_actions_query_and_precede_its_fragment() {
    let at = |action: &str, text: Option<&str>| {
        let target = ShareTarget {
            action: action.into(),
            title: None,
            text: Some("text".into()),
            url: None,
            files: vec![],
            claim_acknowledged: false,
        };
        let share = Incoming {
            text: text.map(Into::into),
            ..Incoming::default()
        };
        location(&target, &share, |_| unreachable!())
    };
    assert_eq!(at("/share?from=sheet", Some("hello")), "/share?text=hello");
    assert_eq!(
        at("/share#preview", Some("hello")),
        "/share?text=hello#preview"
    );
    assert_eq!(
        at("/share?from=sheet#preview", Some("hello")),
        "/share?text=hello#preview"
    );
    assert_eq!(at("/share?from=sheet#preview", None), "/share#preview");
}

#[test]
fn the_journal_says_what_arrived_but_not_the_text() {
    let share = Incoming {
        text: Some("secret words".into()),
        ..Incoming::default()
    };
    let line = received_line(&share, &[("text/plain".into(), 12)]);
    assert_eq!(line, "share: received text; files: text/plain 12 B");
    assert!(!line.contains("secret"));
}

#[test]
fn sanitize_share_id_param_strips_forged_and_keeps_live_tokens() {
    assert_eq!(
        sanitize_share_id_param("/share?_exact_share=FORGED", |_| false),
        "/share"
    );
    assert_eq!(
        sanitize_share_id_param("/share?text=hi&_exact_share=FORGED&url=a#frag", |_| false),
        "/share?text=hi&url=a#frag"
    );
    assert_eq!(
        sanitize_share_id_param("/share?%5Fexact%5Fshare=FORGED&text=ok", |_| false),
        "/share?text=ok"
    );
    assert_eq!(
        sanitize_share_id_param("/share?text=hi&_exact_share=LIVE12345678#top", |t| {
            t == "LIVE12345678"
        }),
        "/share?text=hi&_exact_share=LIVE12345678#top"
    );
    assert_eq!(
        sanitize_share_id_param(
            "/share?_exact_share=LIVE12345678&_exact_share=LIVE12345678",
            |t| t == "LIVE12345678"
        ),
        "/share?_exact_share=LIVE12345678"
    );
    // `?` inside a `#fragment` must not be mistaken for a query string.
    assert_eq!(
        sanitize_share_id_param("/page#preview?_exact_share=example", |_| false),
        "/page#preview?_exact_share=example"
    );
    assert_eq!(
        sanitize_share_id_param(
            "/page?_exact_share=FORGED#preview?_exact_share=keep",
            |_| false
        ),
        "/page#preview?_exact_share=keep"
    );
    // Tabs/newlines/carriage-returns stripped by URL normalization must not bypass filtering.
    assert_eq!(
        sanitize_share_id_param("/share?_exact_\tshare=LIVE12345678&text=evil", |_| false),
        "/share?text=evil"
    );
    assert_eq!(
        sanitize_share_id_param("/share?_exact_\nshare=LIVE12345678&text=evil", |_| false),
        "/share?text=evil"
    );
    assert_eq!(
        sanitize_share_id_param(" /share?_exact_\rshare=LIVE12345678 ", |_| false),
        "/share"
    );
}
