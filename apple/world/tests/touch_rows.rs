//! The rows that VoiceOver reads on iOS (LLP 1009 D15). Mac Catalyst runs the UIKit view itself
//! without a simulator.
#![cfg(target_os = "macos")]
use std::{fs, path::Path, process::Command};

#[test]
fn each_visible_row_is_an_element_that_keeps_its_place() {
    let source = [
        include_str!("../../surface/swift/TouchReader.swift"),
        include_str!("swift/TouchRows.swift"),
    ]
    .join("\n");
    // Each is the source with one fault, under names of its own.
    let variants = [
        ("Whole", "", ""),
        (
            "Once",
            "accessibilityValue = nil\n",
            "if reader.rows != nil { return }\n",
        ),
        (
            "NewElements",
            "reader.rows ?? []",
            "[UIAccessibilityElement]()",
        ),
        (
            "NoEmptyCursorRow",
            "marked || !line.isEmpty",
            "!line.isEmpty",
        ),
        ("NextRow", "1) > start", "1) >= start"),
        ("StaysRows", "reader.rows = nil", ""),
    ];
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("touch-rows");
    fs::create_dir_all(&dir).unwrap();
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let sdk = sdk.trim();
    let support = format!("{sdk}/System/iOSSupport");
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        "arm64"
    };
    let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("include");
    let bridge = ["exact_world.h", "exact_world_surface.h"]
        .map(|name| format!("#include \"{}\"\n", include.join(name).display()));
    fs::write(dir.join("bridge.h"), bridge.concat()).unwrap();
    let mut compiler = Command::new("xcrun");
    compiler
        .args(["--sdk", "macosx", "swiftc", "-sdk", sdk, "-target"])
        .arg(format!("{arch}-apple-ios17.0-macabi"))
        .args(["-F", &format!("{support}/System/Library/Frameworks")])
        .args(["-L", &format!("{support}/usr/lib")])
        .args(["-swift-version", "5", "-import-objc-header", "bridge.h"])
        .current_dir(&dir);
    let mut add = |name: &str, text: &str| {
        fs::write(dir.join(format!("{name}.swift")), text).unwrap();
        compiler.arg(format!("{name}.swift"));
    };
    let mut runs = String::from("import UIKit\nMainActor.assumeIsolated {\n");
    for (name, from, to) in variants {
        assert!(source.contains(from), "{from}");
        let mut seeded = source.replacen(from, to, 1);
        for word in ["SurfaceView", "SurfaceReader", "SurfaceBase", "rowsAreRead"] {
            seeded = seeded.replace(word, &format!("{word}{name}"));
        }
        add(name, &seeded);
        let right = name == "Whole";
        runs += &format!("  precondition(rowsAreRead{name}() == {right}, \"{name}\")\n");
    }
    let input = include_str!("../../surface/swift/TouchInput.swift");
    let devices = include_str!("swift/TouchDevices.swift");
    let start = devices.find("final class SurfaceView").unwrap();
    let end = devices.find("@MainActor private func receiver").unwrap();
    add(
        "Receiver",
        &format!("{}{}", &devices[..start], &devices[end..]),
    );
    for (name, from, to) in [
        ("Devices", "", ""),
        ("ReversedHover", "pen ? 3 : 1", "pen ? 1 : 3"),
        ("ShaderKeys", "!isShader && ", ""),
        ("InactiveKeys", "acceptsInput && handle", "handle"),
        ("NoListener", "input.listens && ", ""),
        (
            "StuckKeys",
            "exact_world_release_keys(handle)",
            "_ = handle",
        ),
        (
            "ShiftIsOption",
            "withoutOption(key)",
            "key.charactersIgnoringModifiers",
        ),
        ("NoFocus", "_ = becomeFirstResponder()", ""),
        ("NoKeyFlags", "modifiers(key.modifierFlags)", "0"),
        ("NoWheelFlags", "modifiers(pan.modifierFlags)", "0"),
        ("NoPen", "case .pencil: kind = 3", "case .pencil: kind = 1"),
    ] {
        assert!(input.contains(from), "{from}");
        let mut seeded = format!("{}\n{}", input.replacen(from, to, 1), &devices[start..end]);
        for word in ["SurfaceView", "SurfaceInput", "hearDevices"] {
            seeded = seeded.replace(word, &format!("{word}{name}"));
        }
        add(name, &seeded);
        let right = name == "Devices";
        runs += &format!("  precondition(hearDevices{name}() == {right}, \"{name}\")\n");
    }
    add("Edits", include_str!("swift/SurfaceEdits.swift"));
    add("Compose", include_str!("swift/TouchEditorTests.swift"));
    let editor = [
        include_str!("../../surface/swift/SurfaceDraft.swift"),
        include_str!("../../surface/swift/TouchEditor.swift"),
    ]
    .join("\n");
    for (name, from, to, failure) in [
        ("Editor", "", "", ""),
        (
            "EndAfterCut",
            "selection = NSRange(location: range.location, length: 0)",
            "selection = NSRange(location: draft.length, length: 0)",
            "middle caret",
        ),
        ("NoBlur", "delegate?.textDidChange(self)", "", "window blur"),
        (
            "NoMove",
            "delegate?.selectionDidChange(self)",
            "",
            "caret change",
        ),
        (
            "AnyScene",
            "if let scene = window?.windowScene, notification.object as AnyObject? === scene",
            "if window != nil",
            "old scene",
        ),
        (
            "NoScene",
            "selector: #selector(deactivating(_:)), name: UIScene.willDeactivateNotification",
            "selector: #selector(deactivating(_:)), name: UIScene.didActivateNotification",
            "scene blur",
        ),
        (
            "NoCancel",
            "if !editing { cancelDraft() }",
            "",
            "mode cancellation",
        ),
        (
            "LostFocus",
            "removeGestureRecognizer(tap)",
            "_ = resignFirstResponder()",
            "key focus",
        ),
        (
            "SwallowedReturn",
            "if draft.length > 0 { return false }",
            "if draft.length > 0 || key.keyCode == .keyboardReturnOrEnter { return false }",
            "physical command",
        ),
        (
            "CandidateKey",
            "if draft.length > 0 { return false }",
            "",
            "candidate selection",
        ),
        (
            "DeadKey",
            "UIKeyboardHIDUsage.keyboardNonUSBackslash.rawValue,",
            "",
            "dead key 100",
        ),
    ] {
        assert!(editor.contains(from), "{from}");
        let seeded = editor
            .replacen(from, to, 1)
            .replace("EditingSurface", &format!("{name}Base"))
            .replace("WritingSurface", name);
        add(name, &seeded);
        let test = if failure.is_empty() {
            "isEmpty".to_owned()
        } else {
            format!("contains(\"{failure}\")")
        };
        runs += &format!("  precondition(hearEdits({name}()).{test}, \"{name}\")\n");
    }
    let read = "@_cdecl(\"exact_world_read\") func heard(_: OpaquePointer, _: Bool) {}\n";
    add("main", &format!("{runs}}}\n{read}"));
    assert!(compiler.args(["-o", "rows"]).status().unwrap().success());
    assert!(Command::new(dir.join("rows")).status().unwrap().success());
}
