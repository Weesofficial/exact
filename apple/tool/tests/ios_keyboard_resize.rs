#![cfg(target_os = "macos")]

//! Exercise the production keyboard, app and fold hosts in an iOS simulator.
//! Check guide and notification races, floating and docked caret visibility,
//! hardware typing, settled heights, duplicate layouts, ownership and erasure.
//! Compile each fault separately and require its own diagnostic.

use exact_apple_tool::simulator::Simulator;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

const KEYBOARD_LINKS_SWIFT: &str = include_str!("navigation/KeyboardLinks.swift");

#[path = "keyboard/harness.rs"]
mod harness;
#[path = "keyboard/repeat.rs"]
mod repeat;
#[path = "keyboard/reveal.rs"]
mod reveal;
use harness::KEYBOARD_RESIZE_HARNESS_SWIFT;

#[test]
#[ignore = "runs production and seeded hosts on a dedicated iOS simulator"]
fn ios_keyboard_notifications_resize_viewport_and_update_fold_host() {
    let sdk = exact_apple_tool::sdk_tool(
        "xcrun",
        &exact_apple_tool::strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let fold_sdk = exact_apple_tool::build::fold_sdk_source(&sdk).unwrap();
    let triple = sim_target();
    let app = include_str!("../../swift/App.swift");
    let app_src = app.replacen("@main\n", "", 1);
    let kb_src = include_str!("../../keyboard/KeyboardHost.swift");
    let drag = include_str!("../../keyboard/KeyboardDrag.swift");
    let field_src = include_str!("../../swift/FieldCommands.swift");
    let focus = concat!(
        include_str!("../../swift/FieldFocus.swift"),
        include_str!("../../swift/TakeFocus.swift")
    );
    let autofocus = include_str!("../../swift/FieldAutofocus.swift");
    let search = include_str!("../../search/HeaderSearch.swift");
    let field = include_str!("../../swift/Field.swift");
    let offsets = &field[field.find("extension TextInputView {").unwrap()
        ..field.find("extension Snapshot {").unwrap()];
    // The small scene of this test cannot compile the rest of the file.
    let owners = [
        "floatingSearchEditor",
        "nativeSearchField",
        "searchFieldOwner",
        "preserveSidebarEdit",
    ]
    .map(|name| {
        let head = format!("@MainActor\nfunc {name}(");
        let function = &search[search.find(&head).expect(name)..];
        &function[..function.find("\n}\n").unwrap() + 3]
    })
    .concat();
    let kb_src =
        format!("{kb_src}\n{drag}\n{field_src}\n{focus}\n{autofocus}\n{offsets}\n{owners}");
    let fold_src = include_str!("../../fold/FoldHost.swift");

    let caret = include_str!("navigation/KeyboardCaret.swift");
    let drags = include_str!("keyboard/DragChecks.swift");
    let harness = format!("{KEYBOARD_RESIZE_HARNESS_SWIFT}{caret}{drags}");
    let compile_full = |dir: &Path, kb: &str, name: &str| -> PathBuf {
        let app_path = dir.join("App.swift");
        let kb_path = dir.join("KeyboardHost.swift");
        let fold_path = dir.join("FoldHost.swift");
        let links_path = dir.join("Links.swift");
        let harness_path = dir.join("Harness.swift");
        let bin_path = dir.join(name);
        fs::write(&app_path, &app_src).unwrap();
        fs::write(&kb_path, kb).unwrap();
        fs::write(&fold_path, fold_src).unwrap();
        fs::write(&links_path, KEYBOARD_LINKS_SWIFT).unwrap();
        fs::write(&harness_path, &harness).unwrap();
        let out = Command::new("xcrun")
            .args([
                "swiftc",
                "-parse-as-library",
                "-sdk",
                &sdk,
                "-target",
                &triple,
                "-swift-version",
                "5",
                "-D",
                "VIEWPORT",
                "-D",
                "FIELD",
                "-D",
                "SCROLL",
                "-D",
                "REFERENCE",
                app_path.to_str().unwrap(),
                kb_path.to_str().unwrap(),
                fold_path.to_str().unwrap(),
                fold_sdk.to_str().unwrap(),
                links_path.to_str().unwrap(),
                harness_path.to_str().unwrap(),
                "-o",
                bin_path.to_str().unwrap(),
            ])
            .output()
            .expect("compile ios keyboard resize harness");
        assert!(
            out.status.success(),
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        bin_path
    };

    let tmp = tempfile::tempdir().unwrap();
    let mut controls = Vec::new();
    let mut fault = |name: &str, source: String, failure: &'static str| {
        assert_ne!(source, kb_src, "{name} must change the keyboard host");
        controls.push((compile_full(tmp.path(), &source, name), failure));
    };

    // P9: App.swift without KeyboardHost.swift (minimal hello/reference configuration) must
    // compile cleanly and emit zero KeyboardHost symbols.
    let no_kb_harness = KEYBOARD_RESIZE_HARNESS_SWIFT.replace(
        "controller.fitViewport(session, cover: false)",
        "session.viewportCover = false",
    );
    let no_kb_app = tmp.path().join("AppNoKb.swift");
    let no_kb_fold = tmp.path().join("FoldNoKb.swift");
    let no_kb_harness_path = tmp.path().join("HarnessNoKb.swift");
    let no_kb_bin = tmp.path().join("ios_keyboard_no_kb");
    fs::write(&no_kb_app, &app_src).unwrap();
    fs::write(&no_kb_fold, fold_src).unwrap();
    fs::write(&no_kb_harness_path, &no_kb_harness).unwrap();
    let mut minimal = Command::new("xcrun");
    minimal.args([
        "swiftc",
        "-parse-as-library",
        "-Osize",
        "-whole-module-optimization",
        "-sdk",
        &sdk,
        "-target",
        &triple,
        "-swift-version",
        "5",
        "-D",
        "REFERENCE",
        no_kb_app.to_str().unwrap(),
        no_kb_fold.to_str().unwrap(),
        fold_sdk.to_str().unwrap(),
        no_kb_harness_path.to_str().unwrap(),
        "-o",
        no_kb_bin.to_str().unwrap(),
    ]);
    let symbols = |command: &mut Command| {
        let out = command.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let nm = Command::new("xcrun")
            .arg("nm")
            .arg(&no_kb_bin)
            .output()
            .unwrap();
        assert!(nm.status.success());
        String::from_utf8(nm.stdout).unwrap()
    };
    assert!(!symbols(&mut minimal).contains("KeyboardHost"));

    // A fold reader links keyboard resizing without fields or a settled-height subscription.
    let links = tmp.path().join("FoldLinks.swift");
    fs::write(&links, KEYBOARD_LINKS_SWIFT).unwrap();
    let fold_only = symbols(
        minimal
            .arg(links)
            .arg(exact_apple_tool::root().join("apple/keyboard/KeyboardHost.swift")),
    );
    assert!(fold_only.contains("KeyboardHost") && !fold_only.contains("CAKeyframeAnimation"));

    let bin = compile_full(tmp.path(), &kb_src, "ios_keyboard_resize");

    let race_seed_src = kb_src.replacen(
        "    observedFrame = rect",
        "    let prev = controller?.viewIfLoaded.flatMap { openKeyboardMinY(in: $0) }\n    observedFrame = rect",
        1,
    ).replacen("minY != laidOutMinY", "minY != prev", 1);
    fault(
        "ios_keyboard_race_seed",
        race_seed_src,
        "first-open keyboardWillChangeFrameNotification must shrink",
    );
    for (name, from, to, failure) in [
        (
            "composer_leaves_early",
            "alignComposer(rows, in: window, startsHidden: startsHidden, endsHidden: minY == nil)",
            "_ = rows",
            "missed keyboard edge",
        ),
        (
            "composer_still_moves",
            "composer?.layer.removeAnimation(forKey: \"keyboardEdge\")",
            "",
            "interrupted composer still moves",
        ),
        (
            "composer_finishes_on_reversal",
            "resize.stopAnimation(true)",
            "resize.stopAnimation(false)\n    resize.finishAnimation(at: .end)",
            "keyboard jumped on reversal",
        ),
        (
            "composer_moves_panel",
            "for (row, before) in rows.dropLast() {",
            "for (row, before) in rows.dropLast().reversed() {",
            "composer moved the whole page",
        ),
        (
            "composer_skips_inset_on_open",
            "startsHidden ? window.bounds.maxY : frame.maxY",
            "frame.maxY",
            "composer missed the inherited spring",
        ),
        (
            "composer_skips_inset_on_close",
            "endsHidden ? window.bounds.maxY : session.convert",
            "session.convert",
            "composer missed the inherited spring",
        ),
        (
            "composer_uses_page_spring",
            "raised(keyboardRate)",
            "raised(pageRate)",
            "composer missed the inherited spring",
        ),
        (
            "composer_fixed_height",
            "guard abs(edge) < 1",
            "guard before.height == after.height, abs(edge) < 1",
            "missed keyboard edge",
        ),
        (
            "swipe_stale_top",
            "y: guide.minY, width: bounds.width",
            "y: local.minY, width: bounds.width",
            "back swipe handoff: content ends",
        ),
        (
            "swipe_lost_report",
            "if moved || resized { keyboardGuideMoved(controller) }",
            "if moved { keyboardGuideMoved(controller) }",
            "handoff missed the local guide change",
        ),
        (
            "swipe_foreign_editor",
            "controller?.sessions.contains(where: { Self.owns(input, in: $0) }) == true",
            "true",
            "a foreign editor claimed the sideways guide",
        ),
        (
            "keyboard_late",
            "view.publishLayout()",
            "_ = view",
            "viewport missed the keyboard animation",
        ),
        (
            "drag_deaf",
            "pan.addTarget(KeyboardHost.self, action: action)",
            "",
            "the page stayed behind the finger",
        ),
        (
            "drag_accessory",
            "[.interactive, .interactiveWithAccessory]",
            "[.interactive]",
            "the page stayed behind the finger",
        ),
        (
            "drag_repeated",
            "guard heldFrame != previous else { return }",
            "",
            "a resting finger caused work",
        ),
        (
            "drag_twice",
            "pan.removeTarget(KeyboardHost.self, action: action)",
            "",
            "a list without interactive dismissal followed the guide",
        ),
        (
            "drag_too_high",
            "guide.minY > docked.minY, ",
            "",
            "the page rose above the docked keyboard",
        ),
        (
            "drag_lifted",
            "guard pan.state == .changed,",
            "guard true,",
            "the page left the finger without the keyboard's motion",
        ),
        (
            "drag_list_place",
            "defer { list?.contentOffset.y = start }",
            "",
            "the list left the finger as it grew",
        ),
        (
            "drag_list_lift",
            "defer { draggedList = nil }",
            "draggedList = nil",
            "the list left its bounce when the finger lifted",
        ),
        (
            "drag_list_later",
            "    defer { draggedList = nil }\n",
            "",
            "a drag that had ended still held the list",
        ),
        (
            "drag_list_end",
            "$0.contentOffset.y < -$0.adjustedContentInset.top",
            "true",
            "the list stayed past its end as it grew",
        ),
        (
            "drag_held_on",
            "    heldFrame = nil\n    defer",
            "    defer",
            "the page jumped back with the returning keyboard",
        ),
        (
            "drag_during_opening",
            "      prepareResize(to: minY)\n      root.setNeedsLayout()",
            "      root.setNeedsLayout()",
            "the opening motion went on under the finger",
        ),
        (
            "drag_undocking",
            "abs(guide.minX - docked.minX) <= 1,\n      abs(guide.maxX - docked.maxX) <= 1",
            "true",
            "a scroll moved the page to an undocking keyboard",
        ),
        (
            "drag_stationary_keyboard",
            "if let sliding {",
            "if let sliding, false {",
            "a sliding sheet missed a stationary keyboard",
        ),
        (
            "drag_slid_sheet",
            ", sliding == nil",
            "",
            "the page moved in a sheet that slides as a whole",
        ),
        (
            "slide_no_return",
            "followReturn(sliding, transition)",
            "",
            "a cancelled slide missed the return",
        ),
        (
            "slide_model_position",
            "return shown.convert(keys, from: root).minY",
            "return nil",
            "the sheet jumped to rest during cancellation",
        ),
        (
            "slide_detached",
            "sheet?.viewIfLoaded?.window != nil, ",
            "",
            "a detached sheet kept resizing",
        ),
        (
            "drag_sized_sheet",
            ", page.frame.height >= rest.height - 1",
            "",
            "the page stayed behind the finger in a sheet that changes its height",
        ),
        (
            "drag_floating",
            "if rest.docked, guide",
            "if guide",
            "a scroll under a floating keyboard moved the page",
        ),
        (
            "keyboard_lower_edge",
            "abs(field.maxY - clip.maxY) <= tolerance",
            "false",
            "a docked field lost its lower edge",
        ),
        (
            "keyboard_animated_field",
            "port.animatedReveal == field",
            "false",
            "reflow lost the animated field target",
        ),
        (
            "keyboard_inset_reader",
            "caretPosition(input, in: scroll, owner: owner) != .hidden",
            "true",
            "a shorter keyboard reclaimed a manual scroll",
        ),
        (
            "short_keyboard_spring",
            "duration: duration, dampingRatio: 1",
            "duration: 0.1, dampingRatio: 1",
            "the keyboard must still be opening",
        ),
        (
            "unfinished_resize",
            "resize.stopAnimation(true)",
            "_ = resize",
            "interrupted resize overshot the screen",
        ),
        (
            "guide_withdrawal",
            "if let previous, previous != reported, let controller { keyboardGuideMoved(controller) }",
            "",
            "the sheet kept a withdrawn floating guide",
        ),
        (
            "guide_pinch",
            " || end == undockedFrame",
            "",
            "a pinch dismissed the last live guide before the frame caught up",
        ),
        (
            "guide_stretched",
            "guard guide.width < root.bounds.width else { return }",
            "guard guide.width < root.bounds.width else { undockedFrame = nil; return }",
            "the editor forgot the floating guide",
        ),
        (
            "guide_undock",
            "if frame != reported { applyKeyboardFrame(frame) }",
            "",
            "a settled floating guide inherited the old docked height",
        ),
        (
            "guide_empty",
            "guard frame != (undockedFrame ?? reported)",
            "guard !reported.isEmpty, frame != (undockedFrame ?? reported)",
            "the empty notification hid a moving keyboard guide",
        ),
        (
            "guide_follow",
            "followsUndockedKeyboard = true",
            "followsUndockedKeyboard = false",
            "the keyboard guide stayed docked",
        ),
        (
            "guide_stale",
            "guard frame != (undockedFrame ?? reported)",
            "guard reported.isEmpty, frame != (undockedFrame ?? reported)",
            "a stale floating report overruled the guide",
        ),
        (
            "guide_reset",
            "moved && !rect.isEmpty",
            "!rect.isEmpty",
            "the return drag left the caret covered",
        ),
        (
            "guide_late",
            " && undockedFrame != rect",
            "",
            "a late report replayed a completed drag",
        ),
        (
            "guide_repeat_guide",
            "guard frame != (undockedFrame ?? reported) else { return }",
            "",
            "the same guide reclaimed a manual scroll",
        ),
        (
            "guide_dismissed",
            "reported != .zero,",
            "",
            "a stale guide reclaimed the editor after dismissal",
        ),
        (
            "floating_unclipped",
            "let exposed = scroll.convert(opening, from: window)",
            "let exposed = visible",
            "the nearest opening put the caret under a parent inset",
        ),
        (
            "floating_carry",
            "if !clip.contains(caret) { choice = nil }",
            "",
            "the parent tried to fix a caret hidden inside a fixed clip",
        ),
        (
            "floating_outer",
            "if best.isFinite { choice = (scroll, target) }",
            "if best.isFinite, choice == nil { choice = (scroll, target) }",
            "the outer reader moved when the inner editor had room",
        ),
        (
            "floating_band",
            "max(keys.maxY, exposed.minY)",
            "keys.maxY",
            "the caret stopped inside the clipped band",
        ),
        (
            "floating_single_axis",
            "guard cost < best",
            "guard dx == 0 || dy == 0, cost < best",
            "the caret stayed outside the clip corner",
        ),
        (
            "floating_cross_range",
            "guard dx == 0 || (next.minX",
            "guard dy != 0 || dx == 0 || (next.minX",
            "an unreachable corner moved the editor",
        ),
        (
            "floating_mask",
            "guard port != nil || view.clipsToBounds else",
            "guard port != nil else",
            "the nearest opening put the caret outside a clipping view",
        ),
        (
            "floating_over_caret",
            "if moved, minY == nil",
            "if false, minY == nil",
            "a floating keyboard covered the insertion point",
        ),
        (
            "floating_vertical_only",
            "guard cost < best",
            "guard dx == 0, cost < best",
            "the horizontal port failed to reveal its caret",
        ),
        (
            "floating_repeated",
            "if moved, minY == nil",
            "if minY == nil",
            "duplicate floating frame reclaimed a manual scroll",
        ),
        (
            "keyboard_resized_port",
            "guard owner.views[id] === scroll,",
            "guard owner.views[id] === scroll, !endsAtKeyboard(scroll),",
            "a shorter port must reveal the caret without a second inset",
        ),
        (
            "keyboard_narrower_list",
            "reflow || scroll.bounds.height < size.height",
            "(atEdge && reflow) || scroll.bounds.height < size.height",
            "a narrower list left the visible caret behind the keyboard",
        ),
        (
            "keyboard_resized_inset_list",
            "guard owner.views[id] === scroll,",
            "guard owner.views[id] === scroll, owner.scrollInsets.applied[id]?.keyboard != true,",
            "a shorter inset list left the caret covered",
        ),
        (
            "keyboard_resized_without_keys",
            "guard owner.views[id] === scroll,",
            "guard owner.views[id] === scroll, owner.scrollInsets.applied[id]?.keyboard == true || endsAtKeyboard(scroll),",
            "a shorter list clipped the editor without a software keyboard",
        ),
        (
            "keyboard_resize_reader",
            "return !caret.isEmpty && clip.contains(caret)",
            "return !caret.isEmpty",
            "a shorter list reclaimed a manual scroll",
        ),
        (
            "keyboard_hardware",
            "if !docked || owner.scrollInsets.applied",
            "if owner.scrollInsets.applied",
            "typing with no software keyboard left the caret hidden",
        ),
        (
            "keyboard_unpaid",
            "let paid = credit(scroll, in: owner)",
            "let paid = UIEdgeInsets.zero",
            "credited padding left the caret under the keyboard",
        ),
        (
            "keyboard_parent_credit",
            "let clear = visible.inset(by: credit(view, in: owner))",
            "let clear = visible",
            "a floating keyboard pushed the caret under a credited header",
        ),
        (
            "keyboard_midpoint_caret",
            "!visible.contains(caret)",
            "!visible.contains(CGPoint(x: caret.midX, y: caret.midY))",
            "a selection stayed behind the docked keyboard until typing",
        ),
        (
            "tracking_selection",
            ".dropFirst().contains",
            ".contains",
            "a selection stayed behind the docked keyboard until typing",
        ),
        (
            "nested_drag",
            " || scroll.isDragging",
            "",
            "the docked editor moved during its parent's drag",
        ),
        (
            "nested_deceleration",
            " || scroll.isDecelerating",
            "",
            "a selection moved the page during inner deceleration",
        ),
        (
            "keyboard_idle_edit",
            "KeyboardHost.reveal(input, in: scroll, owner: owner)",
            "return",
            "typing below the keyboard left the last line covered",
        ),
        (
            "keyboard_clipped_editor",
            "scroll.scrollRectToVisible(target, animated: false)",
            "scroll.scrollRectToVisible(caret, animated: false)",
            "a short editor must fit above the keyboard",
        ),
        (
            "keyboard_covered_caret",
            "scroll.scrollRectToVisible(target, animated: false)",
            "_ = target",
            "docked keyboard left the insertion point covered",
        ),
        (
            "keyboard_covers_button",
            "if target > offset ||",
            "if false ||",
            "the keyboard left the end of a form covered",
        ),
        (
            "keyboard_next_field",
            "self.showWhatFollows(in: window) }\n      }",
            "_ = window }\n      }",
            "the next field stayed at the keyboard",
        ),
        (
            "keyboard_sheet_grows",
            "if scroll.bounds.height > height {",
            "if scroll.bounds.height < height {",
            "a growing sheet stayed scrolled",
        ),
        (
            "keyboard_sheet_start",
            "(same ? lead : nil)",
            "nil",
            "a growing sheet stayed scrolled",
        ),
        (
            "keyboard_sheet_reader",
            "abs(scroll.contentOffset.y + scroll.adjustedContentInset.top - lead.to) < 0.5,",
            "true,",
            "a growing sheet took back a manual scroll",
        ),
        (
            "keyboard_sheet_moving",
            "!scroll.isDecelerating, let id = UInt32(exactly: scroll.tag), framing",
            "let id = UInt32(exactly: scroll.tag), framing",
            "a growing sheet stopped a moving form",
        ),
        (
            "keyboard_sheet_inset",
            ".map { $0.from - rest }",
            ".map { $0.from }",
            "a growing sheet stayed scrolled",
        ),
        (
            "keyboard_shorter",
            "{ lead = nil }",
            "{}",
            "a shorter keyboard moved the form",
        ),
        (
            "keyboard_duplicate_layout",
            "previous != clearance",
            "true",
            "unchanged keyboard reclaimed a manual scroll",
        ),
        (
            "keyboard_focused_selection",
            "guard field !== prior,",
            "guard false, field !== prior,",
            "expanding search lost the selection",
        ),
        (
            "keyboard_selection",
            "field.selectedTextRange = range",
            "field.selectedTextRange = nil",
            "replacement field lost the selection",
        ),
        (
            "keyboard_copy_mark",
            "field.markedTextRange == nil",
            "true",
            "copied a selection from marked text",
        ),
        (
            "keyboard_overwrite_mark",
            "selection, field.markedTextRange == nil,",
            "selection,",
            "overwrote the new composition",
        ),
        (
            "keyboard_steal",
            "KeyboardHost.firstResponder(in: window) == nil, field.becomeFirstResponder()",
            "field.becomeFirstResponder()",
            "sidebar took focus from another editor",
        ),
        (
            "keyboard_missing_resume",
            "func preserveSidebarEdit(_ primary: UINavigationController) {",
            "func preserveSidebarEdit(_ primary: UINavigationController) { return",
            "moving the sidebar ended an active edit",
        ),
        (
            "keyboard_missed_zero",
            "minY == nil || selectEditor",
            "rect.isEmpty || selectEditor",
            "undocking must clear settled height",
        ),
        (
            "keyboard_hidden",
            ", !view.accessibilityElementsHidden",
            "",
            "covered editor remained accessible",
        ),
        (
            "keyboard_duplicate",
            "view !== nav.navigationBar, ",
            "",
            "navigation bar published the editor twice",
        ),
        (
            "keyboard_search_ancestry",
            "if nativeSearchField(input) { return false }",
            "",
            "retired search cannot regain ownership by ancestry",
        ),
        (
            "keyboard_forwarded",
            "let focused = view.isFirstResponder",
            "if view.isFirstResponder { return view }\n    let focused = false",
            "a forwarding container must yield its editor",
        ),
        (
            "keyboard_tag",
            "view.tag == Int(id), ",
            "",
            "a different node tag cannot receive field commands",
        ),
        (
            "keyboard_inactive",
            "if kind == 3, let window, window.isKeyWindow, !window.isHidden,",
            "if kind == 3, let window,",
            "an inactive window cannot dismiss a presented editor",
        ),
        (
            "keyboard_subtree",
            "return host.views[id] === input",
            "return input.isDescendant(of: view)",
            "presented editor must own the settled height",
        ),
        (
            "keyboard_retired",
            "return host.views[id] === input",
            "return host.views[id] != nil",
            "a replaced editor cannot confirm a pending height",
        ),
        (
            "keyboard_local_focus",
            "view.tag == Int(id), view.window === window",
            "view.tag == Int(id), view.isDescendant(of: self)",
            "presented editor must receive focus and local dismissal",
        ),
        (
            "keyboard_refocus",
            "old?.generation != node.generation",
            "true",
            "retained and unmarked fields cannot recapture focus",
        ),
        (
            "keyboard_forced_blur",
            "endEditing(false)",
            "endEditing(true)",
            "command-only order and local dismissal",
        ),
        (
            "keyboard_stale_end",
            "guard let end, end == observedFrame",
            "guard let end",
            "stale completion must be ignored",
        ),
        (
            "keyboard_child_dock",
            "let root = source.controller?.viewIfLoaded",
            "let root = Optional(host)",
            "floating keyboard spanning a child reserved its bottom edge",
        ),
        (
            "keyboard_partial_width",
            "      local.minX <= safe.minX + 1, local.maxX >= safe.maxX - 1,",
            "",
            "partial-width keyboard must leave the viewport and fold sample unchanged",
        ),
        (
            "ios_keyboard_no_observers",
            "UIResponder.keyboardWillChangeFrameNotification,",
            "UIResponder.keyboardDidShowNotification,",
            "first-open keyboardWillChangeFrameNotification must shrink",
        ),
        (
            "ios_keyboard_stale_hide",
            "    observedFrame = rect",
            "    observedFrame = rect == .zero ? nil : rect",
            "keyboardWillHideNotification must restore",
        ),
    ] {
        fault(name, kb_src.replacen(from, to, 1), failure);
    }

    let sim = Simulator::fresh_named("keyboard-resize").expect("owned simulator");
    let fold = sim.run_probe(&no_kb_bin).expect("run fold-only probe");
    assert!(
        fold.status.success(),
        "{}",
        String::from_utf8_lossy(&fold.stderr)
    );
    let res = sim.run_probe(&bin).expect("run keyboard probe");
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("IOS_KEYBOARD_RESIZE_PASSED"),
        "ios keyboard resize test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    let mut misses = Vec::new();
    for (binary, failure) in controls {
        let result = sim.run_probe(&binary).expect("run keyboard mutation");
        let error = String::from_utf8_lossy(&result.stderr);
        if result.status.success() || !error.contains(failure) {
            let name = binary.file_name().unwrap().to_string_lossy();
            misses.push(format!(
                "{name}: expected {failure}, got {}: {error}",
                result.status
            ));
        }
    }
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}

#[test]
#[ignore = "uses a dedicated iOS simulator"]
fn search_suggestions_keep_the_draft_until_one_completion() {
    use exact_apple_tool::{root, sdk_tool, strings};
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("choices");
    let hooks = dir.path().join("Hooks.swift");
    let applier = include_str!("../../swift/Applier.swift");
    let field = include_str!("../../swift/Field.swift");
    let dispose = &applier[applier.find("  func dispose() {").unwrap()
        ..applier.find("    closeActivities(self)").unwrap()];
    let changed = &field[field.find("  func suggestionChanged").unwrap()
        ..field.find("  @objc func edit(_ field:").unwrap()];
    fs::write(
        &hooks,
        format!("import UIKit\nextension SessionView {{\n{dispose}  }}\n{changed}}}"),
    )
    .unwrap();
    let compiled = Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-sdk", &sdk, "-target"])
        .arg(sim_target())
        .arg(hooks)
        .arg(root().join("apple/search/FieldSuggestions.swift"))
        .arg(root().join("apple/scene/Suggestions.swift"))
        .arg(root().join("apple/tool/tests/keyboard/Choices.swift"))
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap();
    assert!(compiled.success());
    let mut device = Simulator::fresh_named("b-datalist").unwrap();
    let result = device.run_probe(&probe);
    device.delete().unwrap();
    let output = result.unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "passed");
}
