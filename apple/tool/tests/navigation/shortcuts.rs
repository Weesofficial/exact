#[path = "../navigation_forms/observer.rs"]
mod observer;

use exact_apple_tool::{build, root, simulator::simctl, Result};

struct Device(String);

impl Drop for Device {
    fn drop(&mut self) {
        let _ = simctl(&["shutdown", &self.0]);
        let _ = simctl(&["delete", &self.0]);
    }
}

#[test]
#[ignore = "checks Edit and keyboard commands for a list on an owned iPad"]
fn copy_and_cut_follow_the_focused_list() -> Result<()> {
    let source = root().join("apple/tool/tests/paste/list-menus/app.contract");
    let product = build::build_simulator_app("list-menus", &source)?;
    let device = Device(simctl(&[
        "create",
        "exact3-f3-list-copy-cut-ipad",
        "iPad Pro 11-inch (M5)",
    ])?);
    simctl(&["bootstatus", &device.0, "-b"])?;
    observer::install(&device.0, &product.bundle)?;
    let test =
        include_str!("../paste/list-menus/Observe.swift").replace("BUNDLE_ID", &product.identifier);
    let out = tempfile::tempdir()?;
    let log = observer::observe(&device.0, out.path(), &test, "Test Case")?;
    assert!(log
        .lines()
        .any(|line| line.contains("testEdit") && line.contains("passed")));
    Ok(())
}

#[test]
fn focused_field_receives_header_and_body_shortcuts() -> Result<()> {
    let source = root().join("apple/tool/tests/navigation/shortcuts/app.contract");
    let product = build::build_simulator_app("shortcuts", &source)?;
    let out = build::product_directory("ui-tests").join("shortcuts");
    let tablet = Device(simctl(&[
        "create",
        "exact3-shortcuts",
        "iPad Pro 11-inch (M5)",
    ])?);
    simctl(&["bootstatus", &tablet.0, "-b"])?;
    observer::install(&tablet.0, &product.bundle)?;
    let log = observer::observe(
        &tablet.0,
        &out,
        include_str!("shortcuts/Observe.swift"),
        "Test Case",
    )?;
    for name in [
        "testFocusedShortcuts",
        "testFullscreenKeys",
        "testSharedShortcut",
        "testPlacedCommands",
        "testGradeByKey",
        "testGradeByMenu",
    ] {
        assert!(
            log.lines()
                .any(|line| line.contains(name) && line.contains("passed")),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn a_hidden_button_leaves_its_shortcut_to_the_shown_one() -> Result<()> {
    let source = root().join("apple/tool/tests/navigation/shortcuts/owners.contract");
    let product = build::build_simulator_app("shortcut-owners", &source)?;
    let out = build::product_directory("ui-tests").join("shortcut-owners");
    let tablet = Device(simctl(&[
        "create",
        "exact3-shortcut-owners",
        "iPad Pro 11-inch (M5)",
    ])?);
    simctl(&["bootstatus", &tablet.0, "-b"])?;
    observer::install(&tablet.0, &product.bundle)?;
    let test = include_str!("shortcuts/Owners.swift").replace("BUNDLE_ID", &product.identifier);
    let log = observer::observe(&tablet.0, &out, &test, "Test Case")?;
    assert!(
        log.lines()
            .any(|line| line.contains("testHiddenOwners") && line.contains("passed")),
        "testHiddenOwners"
    );
    Ok(())
}

#[test]
fn a_button_with_the_undo_chord_answers_the_shake_and_the_menu() -> Result<()> {
    let source = root().join("apple/tool/tests/navigation/shortcuts/undo.contract");
    let product = build::build_simulator_app("shortcut-undo", &source)?;
    let test = include_str!("shortcuts/Undo.swift").replace("BUNDLE_ID", &product.identifier);
    for (name, kind) in [("phone", "iPhone 17"), ("tablet", "iPad Pro 11-inch (M5)")] {
        let device = Device(simctl(&["create", &format!("exact3-undo-{name}"), kind])?);
        simctl(&["bootstatus", &device.0, "-b"])?;
        observer::install(&device.0, &product.bundle)?;
        let out = build::product_directory("ui-tests").join(format!("shortcut-undo-{name}"));
        let log = observer::observe(&device.0, &out, &test, "Test Case")?;
        for test in [
            "testShake",
            "testShakeInDialog",
            "testShakeOnRoute",
            "testBanner",
            "testKeys",
            "testBareKeys",
            "testEditMenu",
        ] {
            let passed = |line: &str| line.contains(&format!("{test}]")) && line.contains("passed");
            assert!(log.lines().any(passed), "{name}: {test}");
        }
    }
    Ok(())
}

#[test]
fn a_controller_button_presses_the_button_that_names_it() -> Result<()> {
    let fixture = root().join("apple/tool/tests/navigation/pads");
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    std::fs::create_dir_all(dir.join("modules/pad/apple")).unwrap();
    for file in [
        "app.contract",
        "app.json",
        "modules/pad/module.contract",
        "modules/pad/apple/Pad.swift",
    ] {
        std::fs::copy(fixture.join(file), dir.join(file)).unwrap();
    }
    for (file, text) in exact_module_schema::local::install::files("gamepad")? {
        let path = dir.join("modules/gamepad").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let product = build::build_simulator_app("pads", &dir.join("app.contract"))?;
    let test = include_str!("pads/Observe.swift").replace("BUNDLE_ID", &product.identifier);
    let device = Device(simctl(&["create", "exact3-pads", "iPhone 17"])?);
    simctl(&["bootstatus", &device.0, "-b"])?;
    observer::install(&device.0, &product.bundle)?;
    let out = build::product_directory("ui-tests").join("pads");
    let log = observer::observe(&device.0, &out, &test, "Test Case")?;
    let passed = |line: &str| line.contains("testControllerButtons]") && line.contains("passed");
    assert!(log.lines().any(passed));
    Ok(())
}

#[test]
fn find_in_a_note_returns_the_selection_and_undo_to_the_editor() -> Result<()> {
    let source = root().join("apple/tool/tests/navigation/shortcuts/find.contract");
    let product = build::build_simulator_app("textarea-find", &source)?;
    let test = include_str!("shortcuts/Find.swift").replace("BUNDLE_ID", &product.identifier);
    let mut device = exact_apple_tool::simulator::Simulator::pad("textarea-find-ios")?;
    observer::install(&device.id, &product.bundle)?;
    let out = build::product_directory("ui-tests").join("textarea-find");
    let log = observer::observe(&device.id, &out, &test, "Test Case")?;
    for name in ["testFind", "testFindComposition", "testFindOnRoute"] {
        let passed = |line: &str| line.contains(&format!("{name}]")) && line.contains("passed");
        assert!(log.lines().any(passed), "{name}");
    }
    device.delete()
}
