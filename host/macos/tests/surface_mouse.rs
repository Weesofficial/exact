//! What the view of a drawn canvas passes on from the mouse and the trackpad (LLP 1009).
#![cfg(target_os = "macos")]
use std::{fs, process::Command};

#[test]
fn a_surface_hears_the_mouse_the_wheel_and_a_pinch() {
    let source = include_str!("../../../apple/surface/swift/MouseInput.swift");
    let variants = [
        ("SurfaceView", "", ""),
        ("LostPen", "event.subtype == .tabletPoint ? 3 : 1", "1"),
        (
            "ClaimRefusal",
            "event.charactersIgnoringModifiers ?? \"\")",
            "event.charactersIgnoringModifiers ?? \"\") || true",
        ),
        ("MiddleForRight", "button == 1 ? 2", "button == 1 ? 1"),
        ("SecondButton", "guard free(event) else { return }", ""),
        (
            "LostRelease",
            "if pressed { return false }",
            "if input.button != nil { return false }",
        ),
        ("NoCancel", "if input.button != nil { point(event, 3) }", ""),
        (
            "AnyRelease",
            "guard input.button == event.buttonNumber",
            "guard input.button != nil",
        ),
        (
            "HoverOutside",
            "free(event), bounds.contains(at(event))",
            "free(event)",
        ),
        (
            "EveryScroll",
            "input.scrolls = !leaves(delta)",
            "input.scrolls = true",
        ),
        (
            "MomentumAlone",
            "steps ? !leaves(delta)",
            "steps || momentum ? !leaves(delta)",
        ),
        (
            "WheelWithoutKeys",
            "Float(delta.y), modifiers(event.modifierFlags)",
            "Float(delta.y), 0",
        ),
        ("AtRest", "guard delta != .zero else { return }", ""),
        (
            "StepsWithPhase",
            "let phase = steps ? 255 :",
            "let phase = steps ? 1 :",
        ),
        (
            "Growth",
            "Float(1 + event.magnification)",
            "Float(event.magnification)",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut compiler = Command::new("xcrun");
    compiler.args(["swiftc", "-swift-version", "5"]);
    let mut add = |name: &str, text: &str| {
        let path = dir.path().join(format!("{name}.swift"));
        fs::write(&path, text).unwrap();
        compiler.arg(path);
    };
    let mut names = String::new();
    for (name, from, to) in variants {
        assert!(source.contains(from), "{from}");
        let seeded = source
            .replacen(from, to, 1)
            .replace("NSEvent.pressedMouseButtons", "buttonsDown")
            .replace("SurfaceView", name)
            .replace("SurfaceInput", &format!("{name}Input"));
        add(
            name,
            &format!("{seeded}\nfinal class {name}: Recorder {{ let input = {name}Input() }}\n"),
        );
        names += &format!("{name}(), ");
    }
    add("WheelDelta", include_str!("../swift/WheelDelta.swift"));
    let views = format!("let views: [Recorder] = [{names}]\n");
    let view = include_str!("../../../apple/surface/swift/SurfaceView.swift");
    let leaves = view.split_once("  func leaves(").unwrap().1;
    let leaves = format!(
        "  func leaves({}\n  }}\n",
        leaves.split_once("\n  }\n").unwrap().0
    );
    let probe = include_str!("SurfaceMouse.swift").replace("// SurfaceView.leaves", &leaves);
    add("main", &(views + &probe));
    let binary = dir.path().join("mouse");
    assert!(compiler.arg("-o").arg(&binary).status().unwrap().success());
    assert!(Command::new(binary).status().unwrap().success());
}

#[test]
fn mac_editor_interprets_surface_keys_and_cancels_its_mark_on_blur() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("composition");
    let editor = include_str!("../../../apple/surface/swift/MouseEditor.swift");
    let mut source = String::from("import AppKit\n");
    let mut runs = String::from("MainActor.assumeIsolated {\n  _ = NSApplication.shared\n");
    for (name, from, to) in [
        ("WritingSurface", "", ""),
        ("DuplicateKey", "== true, !command", "== true, command"),
        (
            "StaleMark",
            "NSWindow.didResignKeyNotification",
            "NSWindow.didBecomeKeyNotification",
        ),
        (
            "LostShortcut",
            "hasMarkedText() || event.modifierFlags.intersection([.control, .command]).isEmpty",
            "true",
        ),
        ("LostConversion", "hasMarkedText() || ", ""),
        ("WrongRange", "withinDraft(range) ?? selection", "selection"),
        (
            "OffscreenCaret",
            "convert(caret, to: nil)",
            "convert(cursor, to: nil)",
        ),
        (
            "WholeMark",
            "hasMarkedText() ? mark :",
            "hasMarkedText() ? NSRange(0..<draft.length) :",
        ),
        (
            "WrongDelete",
            "erase(forward: true)",
            "erase(forward: false)",
        ),
        (
            "StaleCommit",
            "if active { write(text(value), replacing: replacementRange) }",
            "write(text(value), replacing: replacementRange)",
        ),
    ] {
        assert!(editor.contains(from), "{from}");
        source += &editor.replacen(from, to, 1).replace("WritingSurface", name);
        let right = name == "WritingSurface";
        runs += &format!("  precondition(hearsText({name}()) == {right}, \"{name}\")\n");
    }
    let main = dir.path().join("main.swift");
    fs::write(&main, source + &runs + "}\n").unwrap();
    let compile = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "5",
            "../../apple/surface/swift/SurfaceDraft.swift",
            "../../apple/world/tests/swift/SurfaceEdits.swift",
            "tests/SurfaceText.swift",
        ])
        .arg(main)
        .arg("-o")
        .arg(&binary)
        .status()
        .unwrap();
    assert!(compile.success());
    assert!(Command::new(binary).status().unwrap().success());
}
