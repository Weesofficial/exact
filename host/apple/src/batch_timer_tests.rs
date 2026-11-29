#[test]
fn batches_carry_deadlines_and_omit_them_without_timers() {
    let next = super::Batch::new().finish(Some(16.0), false, 0.0, None);
    assert!(next.contains("\"timer_due_ms\":16,"), "{next}");
    assert!(next.contains("\"timers\":true"), "{next}");
    let empty = super::Batch::new().finish(None, false, 0.0, None);
    assert!(!empty.contains("timer_due_ms"), "{empty}");
    assert!(empty.contains("\"timers\":false"), "{empty}");
    assert!(!empty.contains("frames"), "{empty}");
    let mut frames = super::Batch::new();
    frames.frames = true;
    let frames = frames.finish(None, false, 0.0, None);
    assert!(frames.contains("\"frames\":true"), "{frames}");
}
