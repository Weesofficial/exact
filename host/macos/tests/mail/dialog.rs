use super::exercise_list_fixture;

#[test]
#[ignore = "checks native sheet allocations without a router"]
fn dialog_insets() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "DialogInsets",
            include_str!("dialog-insets.contract"),
            include_str!("DialogInsets.swift"),
        );
    }
}

#[test]
#[ignore = "checks fitted route heights and nested detents in AppKit windows"]
fn route_heights() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RouteHeights",
            include_str!("route-heights.contract"),
            include_str!("RouteHeights.swift"),
        );
    }
}

#[test]
#[ignore = "edits a name and confirms an archive preference in native AppKit alerts"]
fn rename_alert() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Rename",
            include_str!("rename.contract"),
            include_str!("Rename.swift"),
        );
    }
}

#[test]
#[ignore = "retires a queued prompt before AppKit presents its sheet"]
fn rename_retirement() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RenameRetirement",
            include_str!("rename.contract"),
            include_str!("RenameRetirement.swift"),
        );
    }
}
