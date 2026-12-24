use super::{acquire_simulator, compile_swift, repo_root, run_on_sim};

#[test]
fn spring_link_rechecks_the_window_hit_and_presented_destination() {
    let root = repo_root();
    let source = root.join("apple/swift/SpringLinks.swift");
    let hit = root.join("apple/swift/LinkHit.swift");
    let offer = root.join("apple/swift/LinkOffer.swift");
    let preview = root.join("apple/swift/LinkPreview.swift");
    let lift = root.join("apple/swift/DragLinks.swift");
    let probe = root.join("apple/tool/tests/navigation/SpringLinkProbe.swift");
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("spring_link");
    let path = root.join("apple/motion/LocalDrop.swift");
    let drop = root.join("apple/motion/DropLinks.swift");
    compile_swift(
        &[&source, &hit, &offer, &preview, &lift, &path, &drop, &probe],
        &["REPORTS"],
        &bin,
    );
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime, verified compilation only");
        return;
    };
    let out = run_on_sim(&sim, &bin);
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("Spring link passed"),
        "{out:?}"
    );
}
