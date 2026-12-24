use super::{check_simulator_probe, check_simulator_sources};

#[test]
fn a_count_update_preserves_a_swipe_and_each_requested_axis_moves_independently() {
    let presenter = concat!(
        include_str!("../../../swift/ScrollPositionAxes.swift"),
        include_str!("../../../swift/ScrollPosition.swift"),
        include_str!("../ScrollPositionScene.swift")
    );
    let probe = include_str!("../ScrollPosition.swift");
    check_simulator_probe(&format!("{presenter}\n{probe}"), "scroll positions passed");
}

#[test]
fn repeated_end_reveals_move_continuously_until_the_reader_takes_over() {
    let viewport = include_str!("../../../swift/Viewport.swift");
    let movement = &viewport[viewport.find("  private func endRevealActive(").unwrap()
        ..viewport.find("  class ViewportScroll:").unwrap()];
    let links = concat!(
        "typealias EndRevealScrollBase = UIScrollView\n",
        "typealias ReportingScrollBase = EndRevealScroll\n",
        include_str!("../../../swift/EndReveal.swift"),
    );
    let probe = include_str!("GrowingEnd.swift");
    check_simulator_sources(
        &[
            links,
            include_str!("../../../swift/Reveal.swift"),
            include_str!("../../../swift/Reports.swift"),
            &format!("{movement}\n{probe}"),
        ],
        "growing end passed",
    );
}

#[test]
fn plain_scroll_interrupts_end_reveals_without_listeners() {
    let probe = concat!(
        "typealias EndRevealScrollBase = UIScrollView\n",
        include_str!("../../../swift/EndReveal.swift"),
        include_str!("../../../swift/ScrollInterruption.swift"),
        include_str!("PlainEnd.swift"),
    );
    check_simulator_probe(probe, "plain end passed");
}
