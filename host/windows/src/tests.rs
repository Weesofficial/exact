use super::Program;

#[test]
fn seeded_picture_alone_keeps_the_window_notifier() {
    let preview = |view| {
        let source = format!("component App:\n  view:\n    {view}\n");
        let plan = contract::compile(&source).unwrap();
        assert!(plan.fetches.is_empty());
        Program::preview(&plan.encode(), "/").unwrap()
    };
    let text = preview("text \"Offline\"");
    assert!(text.notifier(&(), false).is_none());
    assert!(text.notifier(&(), true).is_some());
    let picture =
        preview(r#"image "https://feed.example/cover" aria-label="Cover" width=20 height=20"#);
    assert!(picture.notifier(&(), false).is_some());
}
