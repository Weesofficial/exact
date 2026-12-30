//! Opt-in macOS link emitters for native form controls (`Select`/`Checkbox`/`Switch`/`Range`),
//! multi-layer `BoxShadow`, `Shortcut`s, `ContextMenu`s, `ExactApp` multi-window, ordered
//! `HostCommand`s and text selection (`LLP 1258.001` D1-D3, `LLP 1258.003` D2, `P9`).

use crate::build::SelectedPlan;
use crate::links::{bindings, hooks, optional};
use crate::links_window::{emit_window_links, emit_window_page};
use exact_apple_tool::swift_sources;
use std::fmt::Write;

pub(crate) const PICKER_VALUE: &str = include_str!("../../../apple/scene/PickerValue.swift");
const COLOR_CHOICE: &str = include_str!("../../../apple/scene/ColorChoice.swift");

pub(crate) fn emit_selection(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.field_selection || selected.document_selection || selected.popover_range => [
        include_str!("../swift/TextSegments.swift")
    ]);
    swift_sources!(swift; selected.range_frame || selected.popover_range => [
        include_str!("../swift/IdleFieldFrame.swift")
    ]);
    swift_sources!(swift; selected.popover_range => [include_str!("../swift/PopoverRange.swift")]);
    swift.push_str("@MainActor struct MacEditorData {\n  let textExport = MacTextExport()\n");
    swift_sources!(swift; selected.archive_plan.mac_show_file => ["  let filePreview = MacFilePreview()\n"]);
    swift_sources!(swift; selected.tier2 => ["  weak var glyphAnchor: MacGlyphTextView?\n"]);
    swift_sources!(swift; selected.selection_groups && selected.native_hints => [
        "  var selectionGroup: MacSelectionGroup?\n"
    ]);
    swift_sources!(swift; selected.held_keys => ["  weak var delivered: NSEvent?\n"]
        else "  var delivered: NSEvent? { get { nil } set {} }\n");
    swift_sources!(swift; selected.field_selection || selected.document_selection => [
        "  let selections = MacSelections()\n}\n",
        include_str!("../swift/SelectionEvents.swift"),
        &format!("let macSelectsDocuments = {}\n", selected.document_selection)
    ] else "}\n");
    swift_sources!(swift; selected.field_selection => [include_str!("../swift/SelectionCommands.swift")]
        else "struct MacFieldSelection {\n  @inline(__always) func focus(_ host: SessionView?, _ id: UInt32, _ field: NSView, _ editor: NSTextView?) {}\n  @inline(__always) func reset() {}\n  @inline(__always) func selectionChanged() {}\n  @inline(__always) func edited() {}\n  @inline(__always) func reported(_ range: NSRange) {}\n  @inline(__always) func refresh() {}\n}\nstruct MacFieldCommandStub {\n  @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32, _ edits: MacTextReplacement) -> Bool { false }\n}\ntypealias MacFieldCommand = MacFieldCommandStub\n");
    swift_sources!(swift; selected.field_selection && selected.selection_results => [
        include_str!("../../../apple/selection/SelectionResult.swift"),
        include_str!("../swift/AnswerSelection.swift")
    ]
        else "@inline(__always) func answerMacSelection(_: SessionView, _: UInt32, _: UInt32, _: String) {}\n");
    swift_sources!(swift; selected.document_selection => [
        include_str!("../../../apple/selection/ParagraphRange.swift"),
        "typealias MacDocumentSelection = MacSelectionWatch\n"
    ]
        else "struct MacDocumentSelection {\n  @inline(__always) func bind(_ host: SessionView, _ id: UInt32, _ view: NSView, _ editor: NSTextView) {}\n}\n");
    swift_sources!(swift; selected.document_selection || selected.label_selection => [r#"@MainActor func clearMacDocumentSelection(_ host: SessionView) {
  guard let owner = macInputWindow(host) else { return }
"#, optional(selected.label_selection, "  if let label = host.editorData.glyphAnchor, label.window === owner { label.clearSelection() }\n"),
        optional(selected.document_selection, r#"  for case let view as SceneTextView in host.views.values {
    guard let reader = MacParagraph.reader(view), reader.selectedRange().length > 0,
      reader.window === owner else { continue }
    reader.setSelectedRange(NSRange(location: 0, length: 0))
  }
"#), r#"  NotificationCenter.default.post(name: Notification.Name("exact.documentSelectionCleared"), object: owner)
}
"#] else "@inline(__always) func clearMacDocumentSelection(_ host: SessionView) {}\n");
}

pub(crate) fn emit_live_regions(selected: &SelectedPlan, swift: &mut String) {
    if selected.live_regions {
        use exact_scene::state::{LIVEASSERTIVE, LIVEOFF, LIVEPOLITE};
        writeln!(swift, "let macLivePoliteMask: UInt32 = {LIVEPOLITE}").unwrap();
        writeln!(swift, "let macLiveAssertiveMask: UInt32 = {LIVEASSERTIVE}").unwrap();
        writeln!(swift, "let macLiveOffMask: UInt32 = {LIVEOFF}").unwrap();
    }
    swift_sources!(swift; selected.live_regions || selected.access_actions || selected.list_menus || selected.archive_plan.accessibility_actions || selected.archive_plan.list_rotors => [include_str!("../swift/ShownNodes.swift")]);
    swift_sources!(swift; selected.live_regions => [include_str!("../swift/LiveRegions.swift")]
        else "struct MacLiveRegions { @inline(__always) func applied(_: SessionView, _: Revision? = nil) {} }\n");
}

pub(crate) fn emit_disclosures(selected: &SelectedPlan, swift: &mut String) {
    use exact_scene::state::{COLLAPSED, EXPANDED};
    if selected.disclosures && selected.section_disclosures {
        swift.push_str(include_str!("../swift/SectionDisclosure.swift"));
    }
    swift_sources!(swift; selected.disclosures => [include_str!("../swift/Disclosure.swift"), &format!(
        "let macExpandedMask: UInt32 = {EXPANDED}\nlet macCollapsedMask: UInt32 = {COLLAPSED}\n"
    )] else r#"typealias MacDisclosureBox = SceneBoxView
@inline(__always) func syncMacDisclosure(_ view: SceneControlView, _ snapshot: Snapshot) {}
@inline(__always) func returnMacDisclosureFocus(_ host: SessionView, _ snapshot: Snapshot) {}
"#);
}

pub(crate) fn emit_spinbuttons(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.own_spinbutton => [include_str!("../swift/Spinbutton.swift")]
        else r#"typealias MacSpinbuttonBox = SceneBoxView
@inline(__always) func isMacSpinbutton(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@inline(__always) func syncMacSpinbutton(_ box: SceneBoxView, _ snapshot: Snapshot) {}
"#);
}

pub(crate) fn emit_button_spinner(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.button_spinner => [
        include_str!("../../../apple/scene/SpinnerWords.swift"),
        include_str!("../swift/ButtonSpinner.swift")
    ] else r#"@inline(__always) func macButtonSpinner(_ face: MacButtonFace, _ source: String) -> NSImage? { nil }
@inline(__always) func placeMacButtonSpinner(_ face: MacButtonFace) {}
@inline(__always) func hasMacButtonSpinner(_ face: MacButtonFace?) -> Bool { false }
@inline(__always) func isMacToolbarSpinner(_ symbol: String?) -> Bool { false }
@inline(__always) func showMacToolbarSpinner(_ symbol: String?, in button: NSButton) {}
"#);
}

pub(crate) fn emit_default_focus(selected: &SelectedPlan, swift: &mut String) {
    if selected.default_focus {
        let mask = exact_scene::state::DEFAULTFOCUS;
        writeln!(swift, "let macDefaultFocusMask: UInt32 = {mask}").unwrap();
    }
    swift_sources!(swift; selected.default_focus => [include_str!("../swift/DefaultFocus.swift")]
        else "struct MacDefaultFocus { @inline(__always) func offer(_: SessionView) {} }\n");
}

pub(crate) fn field_cell_accessibility(selected: &SelectedPlan) -> String {
    let cancel = selected.archive_plan.accessibility_actions;
    [
        r#"
  override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
    if selector == #selector(setAccessibilityValue(_:)) { return isEnabled && isEditable }
"#,
        optional(cancel, "    if selector == #selector(accessibilityPerformCancel) { return controlView?.offersCancel == true }\n"),
        r#"    return super.isAccessibilitySelectorAllowed(selector)
  }

  override func setAccessibilityValue(_ value: Any?) {
    setAccessibleText(value, using: super.setAccessibilityValue)
  }
"#,
        optional(cancel, "  override func accessibilityPerformCancel() -> Bool { controlView?.cancelFromHere() == true }\n"),
    ].concat()
}

fn emit_cancel_responders(selected: &SelectedPlan, swift: &mut String) {
    let mask = exact_scene::state::ESCAPEACTION;
    writeln!(swift, "let macEscapeAction: UInt32 = {mask}").unwrap();
    swift.push_str(include_str!("../swift/SystemActions.swift"));
    let forms = selected.form_controls && selected.native_hints;
    let search = selected.search_tokens()
        || (selected.header_search && selected.nav_chrome && selected.native_hints);
    let dates = forms && selected.archive_plan.date_picker;
    let files = forms && selected.archive_plan.file_picker;
    for (enabled, class) in [
        (selected.workspace, "MacWorkspaceTable"),
        (search, "MacHeaderSearch"),
        (forms && selected.day_picker, "MacDatePicker"),
        (dates, "MacTimePicker"),
        (files, "MacFilePicker"),
        (true, "SessionView"),
        (true, "SceneIdentifiedView"),
        (selected.scroll, "SceneScrollView"),
        (
            selected.text_selection && selected.native_hints,
            "MacParagraph",
        ),
        (selected.field, "SceneTextField"),
        (selected.field, "SceneSecureTextField"),
        (selected.field, "SceneTextAreaView"),
        (selected.field, "SceneTextAreaScroll"),
        (forms, "MacFormView"),
        (forms, "MacSwitch"),
        (forms && selected.archive_plan.color_well, "MacColorWell"),
    ] {
        if enabled {
            writeln!(
                swift,
                r#"extension {class} {{
  override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {{
    if selector == #selector(accessibilityPerformCancel) {{ return offersCancel }}
    return super.isAccessibilitySelectorAllowed(selector)
  }}
  override func accessibilityPerformCancel() -> Bool {{ cancelFromHere() }}
}}"#
            )
            .unwrap();
        }
    }

    // AppKit exposes the cell itself for these controls.
    let cancel = r#"  override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
    if selector == #selector(accessibilityPerformCancel) { return controlView?.offersCancel == true }
    return super.isAccessibilitySelectorAllowed(selector)
  }
  override func accessibilityPerformCancel() -> Bool { controlView?.cancelFromHere() == true }"#;
    if search {
        writeln!(swift, "extension MacHeaderSearchCell {{\n{cancel}\n}}").unwrap();
    }
    if forms {
        for (enabled, control, cell) in [
            (true, "MacCheckbox", "NSButtonCell"),
            (true, "MacSlider", "NSSliderCell"),
            (true, "MacSelectButton", "NSPopUpButtonCell"),
            (selected.stepper, "MacStepper", "NSStepperCell"),
            (selected.day_picker, "MacDatePicker", "NSDatePickerCell"),
            (dates, "MacTimePicker", "NSButtonCell"),
            (files, "MacFilePicker", "NSButtonCell"),
        ] {
            if !enabled {
                continue;
            }
            writeln!(
                swift,
                r#"private final class {control}Cell: {cell} {{
{cancel}
}}
extension {control} {{
  override class var cellClass: AnyClass? {{
    get {{ {control}Cell.self }}
    set {{ super.cellClass = newValue }}
  }}
}}"#
            )
            .unwrap();
        }
    }
}

pub(crate) fn emit_access_actions(selected: &SelectedPlan, swift: &mut String) {
    if selected.archive_plan.accessibility_actions {
        emit_cancel_responders(selected, swift);
    }
    swift_sources!(swift; selected.access_actions => [include_str!("../swift/AccessActions.swift")]
        else "struct MacAccessActions { @MainActor func applied(_ host: SessionView, _ revision: Revision? = nil) { refreshListActions(host, revision) } }\n");
    swift_sources!(swift; !selected.list_menus => [
        "@inline(__always) func refreshListActions(_: SessionView, _: Revision?) {}\n"
    ]);
    let swipes = selected.swipe_actions && selected.scroll;
    swift_sources!(swift; selected.access_actions || selected.list_menus || swipes || selected.archive_plan.gestures => [
        include_str!("../swift/ElementActions.swift")
    ]);
}

/// VoiceOver's details of an element, and how it reads a text.
pub(crate) fn emit_spoken_details(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.access_details => [
        include_str!("../../../apple/scene/SceneDetails.swift"),
        include_str!("../swift/AccessDetails.swift")
    ] else "struct MacAccessDetails { @inline(__always) func applied(_: SessionView, _: Revision) {} }\n");
    if selected.spoken_ranges {
        use exact_scene::state::{HIDDEN, LITERALPUNCTUATION, SPEAKNORMAL, SPELLOUT};
        writeln!(
            swift,
            "enum SpokenState {{
  static let normal: UInt32 = {SPEAKNORMAL}
  static let spellOut: UInt32 = {SPELLOUT}
  static let literalPunctuation: UInt32 = {LITERALPUNCTUATION}
  static let hidden: UInt32 = {HIDDEN}
}}"
        )
        .unwrap();
    }
    swift_sources!(swift; selected.spoken_ranges => [
        include_str!("../../../apple/scene/SceneSpeech.swift"),
        include_str!("../swift/SpokenText.swift")
    ] else "struct MacSpokenText { @inline(__always) func applied(_: SessionView, _: Revision) {} }\n");
    swift_sources!(swift; selected.spoken_ranges && selected.text_selection && selected.native_hints => [
        include_str!("../swift/SpokenParagraph.swift")
    ]);
}

pub(crate) fn emit_route_owners(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    if selected.native_chain {
        swift.push_str(include_str!("../swift/SheetChain.swift"));
        swift_sources!(swift; selected.tab_sidebar && selected.archive_plan.mac_sidebar_content => [
            include_str!("../swift/SidebarGeometry.swift")
        ] else "private typealias RouteSource = SheetSource\n");
    } else {
        swift.push_str(include_str!("../swift/PlainSheet.swift"));
    }
    swift.push_str(include_str!("../swift/RouteOwners.swift"));
    swift_sources!(swift; selected.field => [r#"extension AppRoutePane {
  override func mouseDown(with event: NSEvent) {
    endMacFieldEdit(event)
    super.mouseDown(with: event)
  }
}
"#]);
    if !selected.route_sheets {
        return;
    }
    swift.push_str(include_str!("../swift/RoutePlacement.swift"));
    bindings! { header, swift, selected.session_prefix();
        selected.route_inspectors && selected.captured.is_some(), "ExactColumnRect", "inspector_column",
            "void *" => "private let macInspectorColumn";
    }
    let worker = selected.worker_engine && selected.route_inspectors;
    bindings! { header, swift, "exact_worker_";
        worker, "bool", "owners_released", "void *" => "private let macOwnersReleased";
        worker, "int32_t", "attach_inspector", "void *, uint64_t, ExactContentOwnerId, bool" => "let exact_session_attach_inspector";
    }
    swift_sources!(swift; !worker => ["private func macOwnersReleased(_ session: UnsafeMutableRawPointer) -> Bool { true }\n"]);
    swift_sources!(swift; selected.route_inspectors && !selected.scroll => ["@MainActor func saveMacInspectorReader(_ host: SessionView, _ id: ExactContentOwnerId) {}\n"]);
    swift_sources!(swift; selected.route_inspectors => [include_str!("../swift/Inspector.swift")]
        else include_str!("../swift/NoInspector.swift"));
}

pub(crate) fn emit_workspace_links(selected: &SelectedPlan, swift: &mut String) {
    hooks! { swift, selected.double_clicks;
        @MainActor "postMacDoubleClick(_ host: SessionView, _ id: UInt32, _ generation: UInt32, _ event: NSEvent?)" =>
            "if event?.clickCount == 2 { host.postDoubleClick(id, generation: generation) }";
        // A captured release never reaches the view that the click went down in.
        @MainActor "releaseMacDoubleClick(_ host: SessionView, _ event: NSEvent, from down: NSPoint)" =>
            "if event.clickCount == 2 { host.contentHit(at: down)?.mouseUp(with: event) }";
        // A text view takes the release itself while it tracks the selection.
        @MainActor "passMacDoubleClick(_ text: NSView, _ event: NSEvent)" =>
            "if event.clickCount == 2, let up = NSApp.currentEvent, up.type == .leftMouseUp { text.superview?.mouseUp(with: up) }";
    }
    swift_sources!(swift; selected.double_clicks => [include_str!("../swift/DoubleClick.swift")]);
    hooks! { swift, selected.workspace || !selected.route_dividers.is_empty();
        @MainActor "syncMacWorkspace(_ host: SessionView, _ snapshot: Snapshot, _ whole: Bool, _ changed: Set<UInt32>, _ removed: [UInt32], _ revision: Revision)" =>
            ["{\n  host.routeDividers.sync(host, snapshot)\n  syncWorkspacePanes(host, snapshot, whole, changed, removed, revision)\n}"];
    }
    hooks! { swift, selected.workspace;
        @MainActor "syncWorkspacePanes(_ host: SessionView, _ snapshot: Snapshot, _ whole: Bool, _ changed: Set<UInt32>, _ removed: [UInt32], _ revision: Revision)" =>
            "(host.workspaceStorage as? MacWorkspace)?.sync(snapshot, whole: whole, changed: changed, removed: removed, revision: revision)";

        @MainActor "installMacWorkspace(_ window: ExactWindow, _ host: SessionView)" =>
            [r#"{
  let name = (window.delegate as? MacWindowRegistry)?.windowName(host.sessionId) ?? ""
  let workspace = MacWorkspace(host: host, name: name)
  host.workspaceStorage = workspace
  workspace?.install(in: window)
}"#];
        @MainActor "canCloseMacWorkspace(_ window: ExactWindow) -> Bool" =>
            "(window.sessionView?.workspaceStorage as? MacWorkspace)?.windowShouldClose(window) ?? true", "true";
        @MainActor "reviewMacQuit(_ completion: @escaping @MainActor (Bool) -> Void) -> NSApplication.TerminateReply" => [r#"{
  MacWorkspace.review(windows: NSApp.windows.compactMap { $0 as? ExactWindow }, quitting: true, completion: completion)
}"#], ".terminateNow";
    }
    swift_sources!(swift; !selected.workspace => ["@inline(__always) func trimMacWorkspaceCaches(_ host: SessionView) {}\n"]);
    if selected.workspace {
        if !selected.workspace_activation {
            swift_sources!(swift; selected.archive_plan.accessibility_actions => ["final class MacWorkspaceTable: NSTableView {}\n"]
                else "typealias MacWorkspaceTable = NSTableView\n");
        }
        use exact_scene::state::*;
        let mask = SELECTED | PRESSED;
        if selected.archive_plan.mac_table {
            let ids = serde_json::to_string(&selected.workspace_columns).unwrap();
            writeln!(swift, "let macTableIDs = {ids}").unwrap();
            writeln!(swift, "let macAscending: UInt32 = {SORTASCENDING}").unwrap();
            writeln!(swift, "let macDescending: UInt32 = {SORTDESCENDING}").unwrap();
        }
        writeln!(swift, "let macTableSelectionMask: UInt32 = {mask}").unwrap();
    }
}

pub(crate) fn emit_desktop_links(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    if selected.scroll {
        swift_sources!(swift; selected.route_inspectors => [include_str!("../swift/InspectorReader.swift")]
            else include_str!("../swift/NoInspectorReader.swift"));
    }
    let prefix = selected.session_prefix();
    swift_sources!(swift; selected.workspace || !selected.route_dividers.is_empty() => [include_str!("../swift/Dividers.swift")]);
    let pane_choice = selected.archive_plan.pane_choice;
    if pane_choice || !selected.route_dividers.is_empty() {
        swift.push_str("private let macSplits: [UInt32: (name: String, choice: Bool)] = [\n");
        if selected.split_preferences.is_empty() {
            swift.push(':');
        }
        for (route, name, choice) in &selected.split_preferences {
            writeln!(swift, "  {route}: ({name:?}, {choice}),").unwrap();
        }
        swift.push_str("]\n");
        swift.push_str(include_str!("../swift/SplitPreferences.swift"));
        bindings! { header, swift, prefix;
            true, "int32_t", "set_split_width", "void *, uint32_t, uint32_t" => "private let macSetSplitWidth";
        }
    }
    swift_sources!(swift; pane_choice => [include_str!("../swift/PaneChoice.swift")]
        else "struct AppPaneChoice {
  @inline(__always) func restore(_: SessionView) {}
  @inline(__always) func retry(_: SessionView) {}
}
@inline(__always) func macPaneHidden(_: ExactSceneEntry) -> Bool { false }
@inline(__always) func macPaneSuccessor(_: [ExactSceneEntry], _: Set<UInt32>, _: (UInt32) -> Bool) -> UInt32? { nil }
@inline(__always) func enterMacPage(_ host: SessionView, _ page: UInt32, _ target: UInt32) -> Bool { false }
");
    if !selected.route_dividers.is_empty() {
        swift.push_str("private let macRouteDividers: [UInt32: (CGFloat, CGFloat, CGFloat)] = [\n");
        for (route, width, min, max) in &selected.route_dividers {
            writeln!(swift, "  {route}: ({width}, {min}, {max}),").unwrap();
        }
        swift.push_str("]\n");
        swift.push_str(include_str!("../swift/RouteDivider.swift"));
    } else {
        swift.push_str(
            r#"struct AppRouteDividers {
  @inline(__always) func restore() -> Bool { false }
  @inline(__always) func sync(_: SessionView, _: Snapshot) {}
  @inline(__always) func appendStops(to _: inout [NSView], in _: NSWindow) {}
  @inline(__always) func retry() {}
}
@inline(__always) func macRouteDividerCursor(_: NSView?) -> NSCursor? { nil }
@inline(__always) func isMacRouteDivider(_: NSView?) -> Bool { false }
"#,
        );
    }
    if selected.archive_plan.wakelock {
        exact_apple_tool::build::wakelock::register(prefix, header, swift);
        swift.push_str(include_str!(
            "../../../apple/wakelock/WindowVisibility.swift"
        ));
        swift.push_str(include_str!("../swift/DisplayVisibility.swift"));
        swift.push_str(include_str!("../../../apple/wakelock/WakeCombiner.swift"));
        swift.push_str(include_str!("../swift/Wakelock.swift"));
    } else {
        swift.push_str("@inline(__always) func syncMacWakelock(_: SessionView) {}\n@inline(__always) func closeMacWakelock(_: SessionView) {}\n");
    }
    if selected.archive_plan.sounds {
        exact_apple_tool::build::sounds::register(prefix, &selected.sound_files, header, swift);
    } else {
        swift.push_str("@inline(__always) func drainSounds(_: SessionView) {}\n@inline(__always) func closeSounds(_: SessionView) {}\n");
    }
    if selected.archive_plan.event_streams.is_empty() {
        swift.push_str("@inline(__always) func drainEventStreams(_: SessionView) {}\n@inline(__always) func closeEventStreams(_: SessionView) {}\n");
    } else {
        let rows = &selected.archive_plan.event_streams;
        exact_apple_tool::build::streams::register(
            if selected.account.is_some() {
                "exact_account_view_"
            } else {
                prefix
            },
            rows,
            header,
            swift,
        );
    }
    if selected.haptic_commands {
        let prefix = if selected.account.is_some() {
            "exact_account_view_"
        } else if selected.origin {
            "exact_origin_view_"
        } else {
            prefix
        };
        exact_apple_tool::build::haptics::register(prefix, header, swift);
        swift.push_str(include_str!("../../../apple/haptics/HapticCommands.swift"));
    } else {
        swift.push_str("@inline(__always) func drainHapticCommands(_: SessionView) {}\n");
    }
    if selected.haptic_commands || selected.press_cues || selected.swipe_cues {
        exact_apple_tool::build::haptics::cues(swift);
        swift.push_str(include_str!("../swift/Haptics.swift"));
    }
    swift_sources!(swift; selected.press_cues => [include_str!("../swift/PressCues.swift")]);
    hooks! { swift, selected.press_cues;
        @MainActor "cueMacPress(_ host: SessionView, _ event: NSEvent)" => "HapticFeedback.press(host, event)";
    }
    if selected.archive_plan.clipboard_writer {
        exact_apple_tool::build::clipboard::register(
            prefix,
            selected.archive_plan.copy_image,
            header,
            swift,
        );
    } else {
        swift.push_str("func activateClipboardPopover(_: SessionView, _: NSView) {}\n");
        swift.push_str("@inline(__always) func afterClipboardWrites(_: SessionView, _ close: () -> Void) { close() }\n");
        swift.push_str("@inline(__always) func drainClipboardWrites(_: SessionView) {}\n@inline(__always) func closeClipboardWriter(_: SessionView) {}\n");
    }
    let show = selected.archive_plan.mac_show_file;
    swift_sources!(swift; show => [include_str!("../swift/ShowFile.swift")]);
    hooks! { swift, show;
        @MainActor "closeFilePreview(_ host: SessionView)" => "host.editorData.filePreview.close()";
        @MainActor "applyFilePreview(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool" =>
            "host.editorData.filePreview.apply(host, kind, arg)", "false";
    }
    let export = selected.archive_plan.mac_text_export;
    swift_sources!(swift; export => [include_str!("../swift/TextExport.swift")] else r#"
struct MacTextExport {
  @inline(__always) func activation(_ host: SessionView) -> UInt64 { 0 }
}
struct MacExportCommand {
  @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool { false }
}
"#);
    swift_sources!(swift; selected.mouse_press || export => ["let macMouseActivation: UInt32? = SceneNativeEvent.activate.rawValue\n"]
        else "let macMouseActivation: UInt32? = nil\n");
    emit_window_page(selected, header, swift);
    emit_video_and_world_links(selected, swift);
    emit_form_control_links(selected, header, swift);
    emit_box_shadow_links(selected, swift);
    swift_sources!(swift; selected.archive_plan.inline_atoms => [
        include_str!("../../../apple/fonts/AtomPill.swift"),
        include_str!("../swift/AtomText.swift"),
        if selected.archive_plan.atom_press {
            concat!(include_str!("../../../apple/fonts/AtomPress.swift"), include_str!("../swift/AtomPress.swift"))
        } else {
            include_str!("../../../apple/fonts/NoAtomPress.swift")
        }
    ]);
    swift_sources!(swift; selected.run_room => [include_str!("../../../apple/fonts/RunRoom.swift")] else r#"struct RunRoom: Hashable {}
@inline(__always) func readRoom(_: Snapshot, _: UInt32) -> RunRoom { RunRoom() }
"#);
    if selected.archive_plan.text_line_ink {
        header.push_str(exact_apple_tool::build::text_language::LINE_INK);
    }
    swift_sources!(swift; selected.archive_plan.text_line_ink => [
        include_str!("../../../apple/fonts/TextLineInk.swift")
    ] else r#"struct TextLineInk: Hashable {
  var changesWithAppearance: Bool { false }
  init() {}
  init(_: Snapshot, _: UInt32) {}
  func mark(_: inout [NSAttributedString.Key: Any], dark: Bool) {}
}
"#);
    if selected.archive_plan.text_language {
        header.push_str(exact_apple_tool::build::text_language::HEADER);
    }
    swift_sources!(swift; selected.archive_plan.text_language => [
        include_str!("../../../apple/fonts/TextLanguage.swift"),
        include_str!("../swift/ButtonLanguage.swift")
    ] else r#"let macosHasLanguages = false
struct TextLanguage: Hashable {}
@inline(__always) func textLanguage(_: Snapshot, _: UInt32) -> TextLanguage { TextLanguage() }
@inline(__always) func withLanguages(_ nodes: [UInt32], _: Revision) -> [UInt32] { nodes }
@inline(__always) func showLanguage(_: MacButtonFace, _: Snapshot, _: UInt32) {}
"#);
    swift.push_str(optional(
        selected.run_symbol,
        concat!(
            include_str!("../../../apple/fonts/RunSymbol.swift"),
            include_str!("../swift/InlineSymbols.swift")
        ),
    ));
    let reader = selected.text_selection && selected.native_hints;
    swift_sources!(swift; selected.custom_fonts && (selected.growing_textarea || reader) => [
        include_str!("../../../apple/fonts/LayoutLines.swift"),
        optional(selected.growing_textarea, include_str!("../../../apple/fonts/EditorLines.swift")),
        optional(reader, concat!(
            include_str!("../../../apple/fonts/ReaderLayout.swift"),
            include_str!("../swift/ReaderMetrics.swift")
        ))
    ]);
    swift_sources!(swift; selected.archive_plan.inline_atoms || selected.run_room => [
        include_str!("../../../apple/fonts/ShownWords.swift"),
        optional(reader, include_str!("../swift/AtomReader.swift"))
    ]);
    swift_sources!(swift; selected.inline_paragraphs || selected.origin => [
        include_str!("../swift/InlineRuns.swift"),
        if selected.text_decorations {
            include_str!("../swift/TextHighlights.swift")
        } else {
            r#"struct MacHighlights: Hashable {
  init() {}
  init(_: SessionView, _: Snapshot, _: UInt32) {}
  var isEmpty: Bool { true }
  func collapse(_: String, to _: String) {}
  func apply(_: NSMutableAttributedString, _: Bool) {}
}
"#
        },
        optional(
            !selected.archive_plan.inline_atoms,
            "typealias MacAtoms = Void\ntypealias MacJoinedText = String\n",
        ),
        if selected.archive_plan.markdown_runs {
            concat!(include_str!("../../../apple/scene/MarkdownWire.swift"), include_str!("../swift/MarkdownRuns.swift"))
        } else {
            "@inline(__always) func macMarkdownRuns(_: SessionView, _: Snapshot, _: UInt32, _: String, _: inout MacUpdateFonts) -> [MacMarkdownSpan] { [] }\n"
        }
    ] else r#"
struct MacInlineRuns: Hashable {
  static let enabled = false
  var joined: String? { nil }
  var hasLinks: Bool { false }
  var hasPills: Bool { false }
  init() {}
  init(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String, _ fonts: inout MacUpdateFonts) {}
  func attributed(_ style: NSParagraphStyle, _ fallback: Any, _ dark: Bool) -> NSAttributedString? { nil }
}
"#);
    swift_sources!(swift; selected.inline_pills => [include_str!("../../../apple/fonts/PillShape.swift"), include_str!("../swift/InlinePills.swift")] else r#"struct MacRunPill: Hashable { static var none: Self { Self() } }
@inline(__always) func macRunPill(_: Snapshot, _: UInt32, in outer: MacRunPill) -> MacRunPill { outer }
@inline(__always) func macPillRun(_: MacRunPill, _: NSFont) -> Any? { nil }
enum MacPillRun { static let key = NSAttributedString.Key("") }
extension SceneTextView {
  @inline(__always) func drawPills(_: MacLabel, _: NSAttributedString, _: [CTLine], _: [CGPoint],
    shortened: Bool, height: CGFloat, dark: Bool, in: CGContext) {}
}
"#);
    swift_sources!(swift; selected.links && (selected.inline_paragraphs || selected.origin) => [include_str!("../swift/InlineLinks.swift")]
        else r#"struct MacInlineHits {
  @inline(__always) func link(in view: SceneTextView, at point: NSPoint) -> SceneLinkTextView? { nil }
}
extension SceneLinkTextView {
  var inlineBox: (NSView, NSRect)? { nil }
}
"#);
    swift_sources!(swift; selected.links && selected.inline_paragraphs && selected.tier2 => [
        include_str!("../swift/GlyphLinks.swift")
    ]);
    swift_sources!(swift; selected.link_titles && selected.tooltips && (selected.inline_paragraphs || selected.origin) => [
        include_str!("../swift/InlineToolTips.swift")
    ] else r#"struct MacInlineToolTips {
  @inline(__always) func sync(_ view: SceneTextView) {}
  @inline(__always) static func changed(_ link: NSView) {}
  @inline(__always) func textChanged(_ view: SceneTextView) {}
}
"#);
    swift_sources!(swift; reader => [
        include_str!("../../../apple/selection/ParagraphStorage.swift"),
        if selected.selectable_articles {
            concat!(
                include_str!("../../../apple/selection/Article.swift"),
                include_str!("../swift/ReadingArticle.swift")
            )
        } else {
            r#"struct MacReadingOrder {
  @inline(__always) init(host: SessionView? = nil, id: UInt32 = 0) {}
}
"#
        },
        if selected.paragraph_links {
            include_str!("../../../apple/selection/ParagraphLinks.swift")
        } else {
            include_str!("../../../apple/selection/NoParagraphLinks.swift")
        },
        if selected.archive_plan.mac_paragraph_menus {
            include_str!("../swift/ParagraphMenu.swift")
        } else if selected.hover {
            r#"@MainActor class MacParagraphBase: NSTextView {
  private(set) var node: UInt32 = 0
  func bindOwner(_ host: SessionView, _ id: UInt32) { node = id }
}
"#
        } else {
            "typealias MacParagraphBase = NSTextView\nextension MacParagraph { @inline(__always) func bindOwner(_ host: SessionView, _ id: UInt32) {} }\n"
        },
        optional(selected.selection_groups, include_str!("../swift/SelectionGroup.swift")),
        &format!("let macosHasTextHighlights = {}\n", selected.text_decorations),
        include_str!("../swift/SelectableParagraph.swift")
    ] else r#"
@MainActor enum MacParagraph {
  @inline(__always) static func display(_ reader:NSTextView, _ text:NSAttributedString) {}
  @inline(__always) static func reader(_ view: SceneTextView) -> NSTextView? { nil }
  @inline(__always) static func isReader(_ view: NSView) -> Bool { false }
  @inline(__always) static func configure(_ host: SessionView, _ view: SceneTextView, _ snapshot: Snapshot, _ id: UInt32, _ enabled: Bool, _ pointerNone: Bool) {}
}
"#);
    swift_sources!(swift; selected.gradient && selected.native_hints => [
        include_str!("../../../apple/gradient/NativeGradient.swift"),
        optional(selected.archive_plan.background_layers, include_str!("../../../apple/gradient/BackgroundLayers.swift"))
    ]
        else r#"
struct NativeGradient {
  @inline(__always) static func current(_ view: AnyObject) -> NativeGradient? { nil }
  @inline(__always) static func clear(_ view: AnyObject) {}
  @inline(__always) static func configure(_ view: AnyObject, _ snapshot: Snapshot, _ id: UInt32) {}
  @inline(__always) func paint(_ owner: CALayer, dark: Bool) {}
}
"#);
    swift_sources!(swift; selected.share || selected.archive_plan.copy_image => [
        include_str!("../swift/MountedPicture.swift")
    ]);
    swift_sources!(swift; selected.share_template => [
        include_str!("../swift/ShareTemplate.swift")
    ]);
    let files = selected.archive_plan.share_files;
    let observe = selected.archive_plan.share_results || files;
    hooks! { swift, observe;
        @MainActor "retireMacShares(_ host: SessionView)" => "host.sharing.results.pending.removeAll()";
    }
    swift_sources!(swift; selected.share => [
        include_str!("../../../apple/swift/ShareRequest.swift"),
        include_str!("../swift/Share.swift"),
        optional(files, include_str!("../../../apple/share-files/ShareCopies.swift")),
        if files {
            include_str!("../../../apple/share-files/ShareFiles.swift")
        } else {
            include_str!("../../../apple/share-files/NoFiles.swift")
        },
        optional(observe, include_str!("../../../apple/share-outcome/ShareAnswer.swift")),
        if observe {
            include_str!("../swift/ShareResult.swift")
        } else {
            r#"
struct MacShareResults {
  @inline(__always) func observe(_: SessionView, _: UInt64?, _: NSSharingServicePicker, _: (@MainActor () -> Void)?) -> NSSharingServicePickerDelegate? { nil }
  @inline(__always) func refuse(_: SessionView, _: UInt64?) {}
}
"#
        },
        optional(selected.nav_chrome, include_str!("../swift/ShareToolbar.swift")),
        if selected.archive_plan.share_html {
            include_str!("../../../apple/excerpt/Excerpt.swift")
        } else {
            include_str!("../../../apple/excerpt/Plain.swift")
        },
        if selected.archive_plan.share_preview {
            include_str!("../../../apple/share-preview/Preview.swift")
        } else {
            include_str!("../../../apple/share-preview/None.swift")
        }
    ] else r#"
struct MacShare {
  @inline(__always) static var anchorsItems: Bool { false }
  @inline(__always) func apply(_: SessionView, _: UInt32, _: UInt32) {}
}
"#);
    swift_sources!(swift; selected.fades || selected.press_look => [exact_apple_tool::build::motion_wire(selected.archive_plan.box_transforms, selected.view_timelines)]);
    swift_sources!(swift; selected.fades || selected.transform => [include_str!("../swift/ScaleFactors.swift")]);
    swift_sources!(swift; selected.press_look => [include_str!("../swift/PressLook.swift")] else r#"
struct MacPress {
  @inline(__always) func refresh(_ host: SessionView) {}
}
"#);
    hooks! { swift, selected.press_look;
        @MainActor "drawMacPress(_ control: SceneControlView, _ pressed: Bool)" =>
            ["{\n  guard let host = control.enclosingSessionView() else { return }\n  host.press.hold(control, pressed, host)\n}"];
        @MainActor "forgetMacPress(_ control: SceneControlView)" =>
            "control.enclosingSessionView()?.press.forget(control)";
    }
    if selected.fades {
        swift_sources!(swift; selected.timelines => [
            include_str!("../../../apple/motion/TimelineNames.swift"),
            if selected.view_timelines {
                include_str!("../../../apple/motion/ViewTimeline.swift")
            } else {
                exact_apple_tool::build::NO_VIEW_TIMELINE
            },
            include_str!("../swift/Timelines.swift"),
            if selected.drag_timelines { include_str!("../swift/DragTimelines.swift") } else { r#"
struct MacDragTargets {
  func reset() {}
  func remove(_: UInt32) {}
  func bind(_: UInt32, _: UInt32) -> Bool { false }
}
"# },
            if selected.scroll_timelines { include_str!("../swift/ScrollTimelines.swift") } else { r#"
struct MacScrollTargets {
  func reset() {}
  func remove(_: UInt32) {}
  func bind(_: UInt32, _: UInt32, _: ViewTimeline?, _: SessionView) -> Bool { false }
  func sample(_: SessionView) {}
}
"# }
        ] else r#"
struct MacTimelines {
  func remove(_: UInt32) {}
  func update(_: UInt32, _: MotionTimeline?, _: [MotionAnimSpec]) -> Bool { false }
  func drives(_: UInt32) -> Bool { false }
  func sync(_: SessionView, _: Snapshot) {}
}
"#);
    }
    swift_sources!(swift; !selected.scroll_timelines => [
        "@inline(__always) func closeMacScrollTimelines(_: SessionView) {}\n",
        "@inline(__always) func sampleMacScrollTimeline(_: NSView?) {}\n",
        "@inline(__always) func macTimelineCreditChange(_: NSView, _: NSEdgeInsets) -> (() -> Void)? { nil }\n"
    ]);
    swift_sources!(swift; selected.swipes && !selected.drag_timelines => [
        "@inline(__always) func refreshMacSwipes(_: SessionView) {}\n",
        "@inline(__always) func followMacSwipe(_: SessionView, _: UInt32, _: CGFloat) {}\n"
    ]);
    swift_sources!(swift; selected.fades => [
        include_str!("../../../apple/motion/KeyframeTracks.swift"),
        include_str!("../swift/Fades.swift")
    ] else r#"
struct MacFades {
  @inline(__always) func scale(_ id: UInt32, at time: Double? = nil, resting: CGFloat) -> CGFloat? { nil }
  @inline(__always) func compact(floor: Int) {}
  @inline(__always) func retire(_ host: SessionView, _ snapshot: Snapshot, _ removed: [UInt32], _ whole: Bool, _ recycled: (UInt32) -> Bool) {}
  @inline(__always) func apply(_ host: SessionView, _ snapshot: Snapshot, _ updates: [UInt32]) {}
}
"#);
    swift_sources!(swift; selected.archive_plan.box_transforms => [
        include_str!("../../../apple/transform/BoxList.swift"),
        include_str!("../swift/BoxList.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.list_transitions => [
        exact_apple_tool::build::appkit::LIST_TRANSITION
    ]);
    swift_sources!(swift; selected.archive_plan.list_transitions && selected.box_shadow => [
        include_str!("../swift/ListShadows.swift")
    ]);
    swift_sources!(swift; selected.transform => [include_str!("../swift/Transform.swift")]
        else r#"
extension Revision { var macTransformNodes: EmptyCollection<(UInt32, Bool)> { .init() } }
@inline(__always) func macScaleCollapsed(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@MainActor @inline(__always) func placeMacView(_ view: NSView, _ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot) -> Bool {
  let frame = runFrame(view, frame)
  guard view.frame != frame else { return false }
  view.frame = frame
  return true
}
@inline(__always) private func runFrame<T: NSView>(_: T, _ box: CGRect) -> CGRect { box }
"#);
    if selected.layout_transitions && selected.archive_plan.shared_labels {
        swift.push_str(include_str!("../../../apple/transform/SharedLabels.swift"));
        if selected.archive_plan.images {
            swift.push_str(include_str!(
                "../../../apple/transform/SharedPictures.swift"
            ));
        }
    }
    swift_sources!(swift; selected.archive_plan.restart_session => [
        include_str!("../../../apple/restart/Route.swift"),
        include_str!("../swift/AppKitRestart.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.motion_results => [
        include_str!("../../../apple/motion/MotionResults.swift"),
        include_str!("../swift/AnswerMotion.swift")
    ]);
    if selected.archive_plan.motion_results && selected.transitions {
        swift.push_str(include_str!("../swift/MotionFill.swift"));
    }
    if selected.archive_plan.motion_transaction && selected.transitions {
        header.push_str("bool exact_revision_still(const void *);\n");
        swift.push_str(include_str!(
            "../../../apple/transform/MotionTransaction.swift"
        ));
    }
    let worker_layout = selected.layout_transitions && selected.worker_engine;
    swift_sources!(header; worker_layout => ["bool exact_worker_frame_resized(void *);\n"]);
    swift_sources! { swift;
        worker_layout => [r#"
@MainActor struct MacLayoutViewport {
  static let enabled = true
  func changed(_ host: SessionView) -> Bool {
    host.placementScale != host.textScale || (host.session.map(exact_worker_frame_resized) ?? false)
  }
}
"#];
        selected.layout_transitions && !worker_layout => [include_str!("../swift/LayoutViewport.swift")];
        !selected.layout_transitions => [r#"
struct MacLayoutViewport {
  static let enabled = false
  @inline(__always) func changed(_ host: SessionView) -> Bool { false }
}
"#];
    }
    swift_sources!(swift; selected.transitions => [
        optional(selected.scale_keyframes, "struct MacScaleSample { let value: CGFloat? }\n"),
        optional(!selected.scale_keyframes, r#"struct MacScaleSample {
  init(value: CGFloat?) {}
  var value: CGFloat? { nil }
}
"#),
        include_str!("../../../apple/transform/TransitionTiming.swift"),
        include_str!("../swift/Pose.swift"),
        include_str!("../swift/Transitions.swift"),
        if selected.height_transitions { include_str!("../swift/Heights.swift") } else { r#"
struct MacHeights {
  @inline(__always) static func drop(_ view: NSView) {}
  @inline(__always) mutating func placing(_ id: UInt32, _ view: NSView, _ row: ExactSceneTransform?) {}
  @inline(__always) mutating func follow(_ box: NSView, _ timing: ExactSceneTransitionTiming, _ now: CFTimeInterval, _ host: SessionView, _ snapshot: Snapshot) {}
  @inline(__always) func mirror(_ view: NSView, _ host: SessionView) {}
}
"# }
    ] else r#"
struct MacBackground {
  @inline(__always) mutating func configure(_ snapshot: Snapshot, _ node: ExactSceneNode, still: Bool) {}
  @inline(__always) mutating func reset() {}
  @inline(__always) func detach() {}
  var active: Bool { false }
  @inline(__always) func painted(_ layer: CALayer) {}
}
struct MacTransitions {
  @inline(__always) init(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {}
  @inline(__always) mutating func placing(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) {}
  @inline(__always) func apply(_ host: SessionView, _ snapshot: Snapshot) {}
  @inline(__always) static func reset(_ view: NSView) {}
  @inline(__always) static func settleScale(_ view: NSView) {}
  @inline(__always) static func recentreTurn(_ view: NSView) {}
}
"#);
    emit_shortcut_and_context_menu_links(selected, swift);
    emit_window_links(selected, header, swift);
}

fn emit_video_and_world_links(selected: &SelectedPlan, swift: &mut String) {
    let picture = |line| optional(selected.video_picture, line);
    let [layer, float, keeps, close, detach, ready] = [
        " && !pictureNeedsLayer(view)",
        "floatMacVideo(host, kind, word)",
        ", !keepsMacPicture(view)",
        "  floatMacVideo(host, 85, 0)\n",
        "  detachMacPicture(view)\n",
        "  readyMacPicture(vid, host, id, row)\n",
    ]
    .map(picture);
    let report = optional(selected.video_reports, "  reportMacVideo(vid, host, id)\n");
    let media = selected.archive_plan.playback;
    swift_sources!(swift; selected.audio || selected.video_reports || selected.video_picture =>
        [include_str!("../swift/MediaReport.swift")]);
    swift_sources!(swift; selected.audio => [&media.swift(), include_str!("../swift/AudioView.swift")]);
    hooks! { swift, selected.audio;
        @MainActor "macAudioView(_ kind: UInt32, _ id: UInt32, _ scene: Snapshot, _ existing: NSView?) -> NSView?" =>
            "SceneAudioView.matching(kind, id, scene, existing)", "nil";
        @MainActor "retireMacAudio(_ view: NSView)" => "(view as? SceneAudioView)?.stop()";
        @MainActor "closeMacAudio(_ host: SessionView)" => "for case let view as SceneAudioView in host.views.values { view.stop() }";
        @MainActor "configureMacAudio(_ view: NSView, _ host: SessionView, _ id: UInt32, _ scene: Snapshot) -> Bool" =>
            "guard let audio = view as? SceneAudioView else { return false }\n  audio.configure(host, id, scene)\n  return true", "false";
    }
    swift_sources!(swift; selected.video_reports && !selected.audio => [&format!(
        "enum MediaPlayback {{ static let videoTicks = {}\n  static let videoSeeked = {} }}\n",
        selected.archive_plan.playback.video_ticks, selected.archive_plan.playback.video_seeked
    )]);
    swift_sources!(swift; selected.video_controls => [
        &format!("@MainActor func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) {{ view.presentPlaybackControls(shown{layer}) }}\n")
    ] else r#"@inline(__always) func macVideoKeyView(_ view: NSView) -> NSView? { nil }
@inline(__always) func macVideoBlocksFocus(_ responder: NSResponder?) -> Bool { false }
"#);
    swift_sources!(swift; selected.video && !selected.video_controls => ["@inline(__always) func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) {}\n"]);
    swift_sources!(swift; selected.video_seeks => [include_str!("../swift/VideoSeek.swift"),
        "@MainActor func seekMacPlayer(_ view: NSView?, _ second: Double) {\n",
        optional(selected.audio, "  (view as? SceneAudioView)?.audio.seek(to: second)\n"),
        optional(selected.video, "  (view as? SceneVideoView)?.seek(to: second)\n"),
        "}\n"] else &format!(r#"
struct MacVideoSeek {{
  @MainActor @inline(__always) func apply(_ host: SessionView, _ kind: UInt32, _ word: UInt32) {{ {float} }}
}}
"#));
    swift_sources!(swift; (selected.video || selected.video_seeks) && !selected.video_picture => [r#"
@inline(__always) func floatMacVideo(_ host: SessionView, _ kind: UInt32, _ word: UInt32) {}
"#]);
    swift_sources!(swift; selected.video && !selected.video_picture => [r#"@inline(__always) func adoptPicture(_ view: SceneVideoView, _ controls: NSView) {}
"#]);
    hooks! { swift, selected.video;
        @inline(__always) "isVideoSceneKind(_ kind: UInt32) -> Bool" => ["{ kind == SceneKind.video.rawValue }"], "false";
        "makeMacVideoView(_ id: UInt32) -> NSView" =>
            ["{ SceneVideoView(nodeId: id, frame: .zero) }"], "SceneBoxView(nodeId: id, frame: .zero)";
        "isMacVideoView(_ view: NSView) -> Bool" => ["{ view is SceneVideoView }"], "false";
        "prepareMacVideoSnapshot(_ view: NSView)" => "(view as? SceneVideoView)?.prepareForSnapshot()";
    }
    swift_sources!(swift; selected.video => [r#"@MainActor func retireMacVideo(_ view: NSView) {
  guard let view = view as? SceneVideoView"#, keeps, r#" else { return }
  view.stopPlayback()
}
@MainActor func closeMacVideos(_ host: SessionView) {
"#, close, r#"  for case let view as SceneVideoView in host.views.values { view.stopPlayback() }
}
@MainActor func resetRecycledMacVideo(_ view: NSView, newId: UInt32) {
  guard let view = view as? SceneVideoView else { return }
"#, detach, r#"  view.resetForRecycle(newId: newId)
}
@MainActor func configureMacVideoView(_ view: NSView, _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ testId: String?, _ disabled: Bool, _ pointerNone: Bool) -> Bool {
  guard let vid = view as? SceneVideoView else { return false }
  let previous = vid.controls
  let focused = previous.map { (view.window?.firstResponder as? NSView)?.isDescendant(of: $0) == true } ?? false
  let enabledChanged = vid.disabled != disabled
  vid.disabled = disabled
  if focused && disabled { view.window?.makeFirstResponder(nil) }
  vid.pointerNone = pointerNone
  let row: ExactSceneVideoMedia? = snapshot.row(id, .videomedia)
  let src = row == nil ? "" : stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.videomedia.rawValue, UInt64(id), $0)
  }
  let paint: ExactScenePaint? = snapshot.row(id, .paint)
  vid.axHidden = snapshot.isAccessibilityHidden(id)
"#, ready, report, r#"  vid.configure(
    source: src, flags: row?.flags ?? 1, fit: row?.fit ?? 0, label: snapshot.name(id), paint: paint,
    volume: row?.volume ?? 1, rate: row?.rate ?? 1, position: row?.position ?? -1,
    viewport: (snapshot.node(id)?.frame.size ?? .zero, SceneVideoView.displayScale(host.window)))
"#, optional(selected.video_poster, r#"  let poster: ExactSceneImageSource? = snapshot.row(id, .imagesource)
  vid.showPoster(poster == nil ? "" : snapshot.sideText(id, .imagesource), kind: poster?.kind ?? 0,
    fit: row?.fit ?? 0, loader: macWindowImages(host).loader,
    size: snapshot.node(id)?.frame.size ?? .zero, scale: host.textScale)
"#), r#"  if enabledChanged || previous !== vid.controls {
    host.keyViewLoopDirty = true
    if focused { host.restoreRootResponder() }
  }
  vid.setAccessibilityIdentifier(testId ?? "")
  return true
}
"#] else r#"@inline(__always) func retireMacVideo(_ view: NSView) {}
@inline(__always) func closeMacVideos(_ host: SessionView) {}
@inline(__always) func resetRecycledMacVideo(_ view: NSView, newId: UInt32) {}
@inline(__always) func configureMacVideoView(_ view: NSView, _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ testId: String?, _ disabled: Bool, _ pointerNone: Bool) -> Bool { false }
"#);

    swift_sources!(swift; selected.worlds => [&selected.world_selector]);
    swift_sources!(swift; selected.surfaces && selected.surface_colours => [r#"
extension SurfaceView {
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    // A scheme command can follow the last scene of a turn. Read after the scope walk.
    DispatchQueue.main.async { [weak self] in self?.turned() }
  }
}
"#]);
    let surfaces = exact_apple_tool::build::surface_swift_hooks(
        "MacWorldView",
        selected.shaders,
        selected.surface_events,
        selected.surface_colours,
        selected.scene_admission,
        "!retired && snapshot != nil",
        r#"
    flushPendingFocusOut()
    guard let session, let snapshot, let node = snapshot.node(id) else { return }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: id, generation: node.generation)
    _ = postAppNativeEvent(session, target, kind.rawValue, value, snapshot)
    take()
  "#,
    );
    swift_sources!(swift; selected.surfaces => ["extension SessionView {\n", &surfaces, "}\n"]);
    if selected.worlds {
        crate::links::emit_world_view(selected, swift);
        hooks! { swift, selected.surfaces;
            @MainActor "attachMacSurface(_ view: MacWorldView, _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot)" => [r#"{
  guard let view = view as? SurfaceView else { return }
  view.attach(to: host, id)
  view.setAccessibilityLabel(snapshot.name(id))
}"#];
            @MainActor "turnMacSurfaces(_ host: SessionView)" =>
                "for view in host.views.values { (view as? SurfaceView)?.turned() }";
        }
    }
    hooks! { swift, selected.worlds;
        @inline(__always) "isWorldSceneKind(_ kind: UInt32) -> Bool" => ["{ kind == SceneKind.canvas.rawValue }"], "false";
        @MainActor "makeMacWorldView(_ id: UInt32, _ snapshot: Snapshot) -> NSView" =>
            ["{ makeAppWorldView(id, snapshot) }"], "SceneBoxView(nodeId: 0, frame: .zero)";
        @MainActor "isMacWorldView(_ view: NSView) -> Bool" => ["{ view is MacWorldView }"], "false";
        @MainActor "configureMacWorldView(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView, _ testId: String?) -> Bool" => [r#"{
  guard let wv = view as? MacWorldView else { return false }
  if wv.onRecord == nil {
    guard let surface = worldSurface(snapshot.row(id, .site)) else {
      NSLog("Exact world refusal: missing canvas surface for node %u", id)
      return true
    }
    wv.surfaceName = surface
    wv.onRecord = { [weak host] json in
      guard let host, let s = host.session else { return }
      let ok = Array(surface.utf8).withUnsafeBufferPointer { np in
        Array(json.utf8).withUnsafeBufferPointer { jp in
          exact_session_set_surface_record(s, np.baseAddress, np.count, jp.baseAddress, jp.count)
        }
      }
      if ok { host.take() }
    }
    wv.onRefusal = { msg in fputs("exact-macos world refusal: \(msg)\n", stderr) }
  }
  attachMacSurface(wv, host, id, snapshot)
  if wv.window != nil { wv.mountIfNeeded() }
  if let testId { wv.setAccessibilityIdentifier(testId) }
  return true
}"#], "false";
        @MainActor "drainMacWorldCommands(_ host: SessionView)" => [r#"{
  guard let s = host.session else { return }
  turnMacSurfaces(host)
  while true {
    var tPtr: UnsafePointer<UInt8>?
    var mPtr: UnsafePointer<UInt8>?
    var tLen = 0
    var mLen = 0
    if !exact_session_take_surface_message(s, &tPtr, &tLen, &mPtr, &mLen) { break }
    let target = tPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: tLen), as: UTF8.self) } ?? "world"
    let msg = mPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: mLen), as: UTF8.self) } ?? ""
    for v in host.views.values {
      if let wv = v as? MacWorldView, wv.surfaceName == target {
        wv.sendCommand(msg)
      }
    }
  }
}"#];
        @MainActor "closeMacWorldViews(_ host: SessionView)" => [r#"{
  for v in host.views.values {
    (v as? MacWorldView)?.closeHandle()
  }
}"#];
        @MainActor "forwardMacWorldKey(_ host: SessionView, event: NSEvent, down: Bool) -> Bool" => [r#"{
  // Without the focus on one of several, the first that was added has the keys.
  for (_, v) in host.views.filter({ $0.value is MacWorldView }).sorted(by: { $0.key < $1.key }) {
    if let wv = v as? MacWorldView, !wv.isHiddenOrHasHiddenAncestor, wv.sendKeyEvent(event, down: down) {
      return true
    }
  }
  return false
}"#], "false";
        @MainActor "macWorldsMounted(_ host: SessionView) -> Bool" =>
            "host.views.values.contains { $0 is MacWorldView }", "false";
    }
    if selected.worlds {
        hooks! { swift, selected.archive_plan.development;
            @MainActor "enableMacWorldSnapshot(_ handle: OpaquePointer, offscreenProbe: Bool)" =>
                "exact_world_enable_snapshot(handle, offscreenProbe)";
            @MainActor "readMacWorldSnapshot(_ handle: OpaquePointer, _ outW: UnsafeMutablePointer<UInt32>, _ outH: UnsafeMutablePointer<UInt32>, _ outGen: UnsafeMutablePointer<UInt64>, _ buf: UnsafeMutablePointer<UInt8>?, _ cap: Int) -> Int" =>
                "exact_world_take_snapshot(handle, outW, outH, outGen, buf, cap)", "0";
        }
    }
    hooks! { swift, selected.worlds && selected.archive_plan.development;
        @MainActor "macWorldsPendingSnapshot(_ host: SessionView) -> Bool" => [r#"{
  for v in host.views.values {
    if let wv = v as? MacWorldView, !wv.isHiddenOrHasHiddenAncestor, wv.snapshotGeneration() == 0 {
      return true
    }
  }
  return false
}"#], "false";
        @MainActor "prepareMacWorldSnapshot(_ view: NSView) -> Bool" =>
            "(view as? MacWorldView)?.installSnapshotStillLayer() ?? false", "false";
        @MainActor "cleanupMacWorldSnapshot(_ view: NSView)" => "(view as? MacWorldView)?.removeSnapshotStillLayer()";
        @inline(__always) "macWorldSnapshotSupported() -> Bool" => ["{ true }"], "false";
    }
}

fn emit_form_control_links(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    swift_sources!(swift; selected.archive_plan.select_control => [r#"let macTracksSelectPicks = macCoreOffMain
typealias MacSelectPicks = Set<UInt32>

extension SessionView {
  /// The app declines every pending pick of a refused turn.
  func finishSelectPicks(refused: Bool = false) {
    guard !selectPicks.isEmpty, let snapshot else { return }
    for id in selectPicks {
      if !refused, let node = snapshot.node(id), !macFieldSettled(self, node) { continue }
      selectPicks.remove(id)
"#, optional(selected.search_tokens(), r#"      if let field = snapshot.tokenField(id) {
        ((views[field] ?? appSearchField(self, field)) as? MacTokenSearch)?.settleTokens(snapshot, refused)
      }
"#), r#"      (views[id] as? SceneSelectView)?.updateChoices(snapshot)
    }
  }
}
"#] else r#"let macTracksSelectPicks = false
struct MacSelectPicks {
  @inline(__always) func contains(_: UInt32) -> Bool { false }
  @inline(__always) func insert(_: UInt32) {}
}
extension SessionView { @inline(__always) func finishSelectPicks(refused: Bool = false) {} }
"#);
    swift_sources!(swift; selected.slider_marks => [
        include_str!("../../../apple/scene/SliderMarks.swift"),
        include_str!("../swift/SliderMarks.swift")
    ]);
    if selected.form_controls && selected.native_hints {
        swift_sources!(swift; !selected.slider_marks => [
            "@inline(__always) func markMacSlider(_: SceneRangeView, _: ExactSceneFormControl?) {}\n"
        ]);
        swift_sources! { swift;
            selected.archive_plan.control_label => [include_str!("../swift/ControlLabel.swift")];
            selected.archive_plan.date_picker => [PICKER_VALUE];
            selected.day_picker => [
                include_str!("../swift/MacDatePicker.swift"),
                "extension MacDatePicker: MacFormControl {}\n"
            ];
            selected.archive_plan.date_picker => [
                include_str!("../swift/MacTimePicker.swift"),
                "extension MacTimePicker: MacFormControl {}\n"
            ];
            selected.archive_plan.file_picker => [
                include_str!("../swift/FilePicker.swift"),
                if selected.archive_plan.file_folders {
                    include_str!("../../../apple/scene/FileFolders.swift")
                } else {
                    include_str!("../../../apple/scene/FileFoldersStub.swift")
                },
                if selected.archive_plan.file_photos { include_str!("../../../apple/scene/FilePhotos.swift") } else { "" },
                "extension MacFilePicker: MacFormControl {}\n"
            ];
            selected.date_time_picker => [include_str!("../swift/MacDateTimePicker.swift")];
            selected.archive_plan.live_options => [include_str!("../swift/LiveOptions.swift")];
            selected.stepper => [include_str!("../swift/Stepper.swift")];
            selected.archive_plan.color_well => [
                COLOR_CHOICE,
                include_str!("../swift/ColorWell.swift")
            ];
        }
        swift.push_str(include_str!("../../../apple/swift/RangeSteps.swift"));
        exact_apple_tool::build::emit_slider_limits(
            selected.archive_plan.slider_limits,
            false,
            header,
            swift,
        );
        swift_sources!(swift; selected.archive_plan.slider_neutral => [include_str!("../swift/SliderNeutral.swift")]
            else "@inline(__always) func fillMacSlider(_: NSSlider, _: ExactSceneFormControl?) {}\n");
        swift_sources!(swift; selected.range_text => [include_str!("../swift/SliderText.swift")]
            else "@inline(__always) func speakMacRange(_: MacFormView, _: Snapshot?) {}\n");
        let checked = exact_scene::state::CHECKED;
        writeln!(swift, "let macFormCheckedMask: UInt32 = {checked}").unwrap();
        let node = "nodeId: id";
        let frame = "frame: .zero";
        let select = if selected.archive_plan.live_options {
            "LiveSelectView"
        } else {
            "MacMenuView"
        };
        let controls = [
            (true, "select", select, node),
            (true, "checkbox", "SceneCheckboxView", node),
            (true, "switch", "SceneSwitchView", node),
            (true, "range", "SceneRangeView", node),
            (selected.stepper, "stepper", "SceneStepperView", node),
            (
                selected.archive_plan.color_well,
                "color",
                "SceneColorWellView",
                node,
            ),
            (selected.day_picker, "date", "", ""),
            (selected.time_picker, "time", "MacTimePicker", frame),
            (
                selected.archive_plan.file_picker,
                "file",
                "MacFilePicker",
                frame,
            ),
            (
                selected.date_time_picker,
                "datetimelocal",
                "MacDateTimePicker",
                frame,
            ),
        ]
        .into_iter()
        .filter(|row| row.0);
        swift.push_str("@inline(__always) func isFormControlSceneKind(_ kind: UInt32) -> Bool {\n");
        for (index, (_, kind, _, _)) in controls.clone().enumerate() {
            let prefix = if index == 0 { "  " } else { "    || " };
            writeln!(swift, "{prefix}kind == SceneKind.{kind}.rawValue").unwrap();
        }
        swift.push_str(
            r#"}
@MainActor func macFormControlView(_ kind: UInt32, _ old: NSView?, _ id: UInt32, _ scene: Snapshot) -> NSView? {
  switch kind {
"#,
        );
        swift_sources! { swift;
            selected.archive_plan.control_label => [r#"  case SceneKind.box.rawValue where (scene.row(id, .formcontrol) as ExactSceneFormControl?) != nil:
    return old as? MacControlLabel ?? MacControlLabel(nodeId: id, frame: .zero)
"#];
            selected.search_controls => [r#"  case SceneKind.select.rawValue where (scene.row(id, .formcontrol) as ExactSceneFormControl?)?.flags == 256:
    return old as? MacSearchScopes ?? MacSearchScopes()
"#];
        }
        for (_, kind, view, args) in controls {
            let made = match kind {
                "date" => "macDateView(old, id, scene)".to_owned(),
                _ => format!("old as? {view} ?? {view}({args})"),
            };
            writeln!(swift, "  case SceneKind.{kind}.rawValue: return {made}").unwrap();
        }
        swift.push_str("  default: return nil\n  }\n}\n");
    } else {
        swift.push_str(
            r#"@inline(__always) func isFormControlSceneKind(_ kind: UInt32) -> Bool { false }
@inline(__always) func macFormControlView(_ kind: UInt32, _ old: NSView?, _ id: UInt32, _ scene: Snapshot) -> NSView? { nil }
@inline(__always) func macFormControlNodeId(_ view: NSView) -> UInt32? { nil }
@inline(__always) func macFocusTargetView(_ view: NSView) -> NSView { (view as? NSScrollView)?.documentView ?? view }
@inline(__always) func resetRecycledMacFormControl(_ view: NSView, newId: UInt32) {}
@inline(__always) func scriptMacSelectControl(_ view: NSView, _ value: String) -> Bool { false }
@inline(__always) func scriptMacToggleControl(_ view: NSView) -> Bool { false }
@inline(__always) func scriptMacRangeControl(_ view: NSView, _ value: String) -> Bool { false }
@inline(__always) func configureMacFormControlView(
  _ view: NSView, _ id: UInt32, _ node: ExactSceneNode, _ snapshot: Snapshot, _ host: SessionView,
  _ disabled: Bool, _ inert: Bool, _ testId: String?
) -> Bool { false }
"#,
        );
    }
}

fn emit_box_shadow_links(selected: &SelectedPlan, swift: &mut String) {
    let shadow = selected.box_shadow && selected.native_hints;
    swift_sources!(swift; shadow => [r#"@MainActor private func macBoxShadowHost(_ host: SessionView) -> MacBoxShadowHost {
  if let existing = host.boxShadowHostStorage as? MacBoxShadowHost { return existing }
  let created = MacBoxShadowHost()
  host.boxShadowHostStorage = created
  return created
}
"#]);
    hooks! { swift, shadow;
        @MainActor "applyAppBoxShadow(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView)" =>
            "macBoxShadowHost(host).sync(view, id, snapshot, host)";
        @MainActor "retireAppBoxShadow(_ host: SessionView, _ id: UInt32)" =>
            "(host.boxShadowHostStorage as? MacBoxShadowHost)?.retire(id)";
        @MainActor "appOuterShadowCarriers(_ host: SessionView, _ id: UInt32) -> [NSView]" =>
            "(host.boxShadowHostStorage as? MacBoxShadowHost)?.outerCarriers(for: id) ?? []", "[]";
    }
}

fn emit_shortcut_and_context_menu_links(selected: &SelectedPlan, swift: &mut String) {
    hooks! { swift, selected.has_menu_host() && selected.native_hints;
        "appMenuAllowsBack(_ host: SessionView) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.allowsBack ?? true", "true";
        "dispatchAppMenuKeyEquivalent(_ host: SessionView, _ event: NSEvent) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.dispatchKeyEquivalent(event) ?? false", "false";
        "dispatchAppShortcutSpec(_ host: SessionView, _ spec: String) -> Bool" => [r#"{
  guard let menus = host.menuHostStorage as? MacMenuHost, let chord = MacKeyChord.parse(spec)
  else { return false }
  return menus.dispatchShortcut(chord)
}"#], "false";
    }

    hooks! { swift, selected.shortcuts && selected.native_hints;
        "dispatchAppChord(_ host: SessionView, _ event: NSEvent) -> Bool" => [r#"{
  // Window delivery bypasses the menu bar. Queue a matched command by identity
  // before a pending worker action can change which button owns the chord.
  event.type == .keyDown
    && !event.modifierFlags.isDisjoint(with: [.command, .control, .option])
    && dispatchAppMenuKeyEquivalent(host, event)
}"#], "false";
    }

    hooks! { swift, selected.toolbar_menus();
        "toolbarMenuButton(_ title: String, _ target: AnyObject, _ action: Selector) -> NSButton?" =>
            "MacToolbarMenuButton(title: title, target: target, action: action)", "nil";
    }
    hooks! { swift, selected.context_menus && selected.native_hints;
        "snapshotContextMenuTarget(_ snapshot: Snapshot, _ id: UInt32) -> UInt32?" => [r#"{
  let row: ExactSceneContextMenu? = snapshot.row(id, .contextmenu)
  return row.map(\.target)
}"#], "nil";
        "appContextTarget(_ snapshot: Snapshot, _ node: ExactSceneNode) -> Bool" =>
            "node.flags & SceneFlag.nativeContextMenu != 0 || snapshotContextMenuTarget(snapshot, node.node) != nil", "false";
        "appContextHit(_ host: SessionView, _ point: NSPoint) -> NSView?" => [r#"{
  guard let menus = host.menuHostStorage as? MacMenuHost else { return nil }
  menus.locatingOwner = true
  defer { menus.locatingOwner = false }
  return host.contentHit(at: point)
}"#], "nil";
        "appContextClick(_ box: SceneBoxView) -> Bool" => [r#"{
  NSApp.currentEvent?.type == .rightMouseDown
    || (box.enclosingSessionView()?.menuHostStorage as? MacMenuHost)?.locatingOwner == true
}"#], "false";
        "requestAppContextMenu(_ host: SessionView, _ id: UInt32, _ point: NSPoint, _ event: NSEvent?) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.requestMenu(for: id, at: point, event) ?? false", "false";
    }
    hooks! { swift, selected.native_hints && (selected.context_menus || selected.external_links);
        // An NSTextView, a selectable paragraph too, asks for its menu itself.
        "appControlClick(_ host: SessionView, _ event: NSEvent, _ window: NSWindow) -> Bool" => [r#"{
  event.type == .leftMouseDown && event.modifierFlags.contains(.control)
    && window === host.window && host.activePointerRoot(in: window) != nil
    && !(host.contentHit(at: event.locationInWindow) is NSTextView)
}"#], "false";
    }
    hooks! { swift, selected.text_menus && selected.native_hints;
        "appContextText(_ host: SessionView, _ view: NSView) -> UInt32?" => [r#"{
  guard view is SceneTextView || isMacGlyphTextView(view), let scene = host.snapshot,
    let id = host.views.first(where: { $0.value === view })?.key, let node = scene.node(id),
    !scene.inert(id), appContextTarget(scene, node),
    snapshotEffectRow(scene, id)?.interactive != 0
  else { return nil }
  return id
}"#], "nil";
        "appContextTextHit(_ text: SceneTextView, _ point: NSPoint) -> Bool" => [r#"{
  guard !text.isHidden, text.frame.contains(point),
    let host = sequence(first: text as NSView, next: \.superview).lazy.compactMap({
      ($0 as? SceneBoxView)?.enclosingSessionView() ?? $0 as? SessionView
    }).first, (host.menuHostStorage as? MacMenuHost)?.locatingOwner == true
  else { return false }
  return appContextText(host, text) != nil
}"#], "false";
    }
    hooks! { swift, selected.character_ranges && selected.tier2;
        "macGlyphCharacter(_ view: NSView, _ point: CGPoint) -> NSRange?" =>
            "(view as? MacGlyphTextView)?.document.character(at: point)", "nil";
    }
    if selected.archive_plan.app_modules {
        hooks! { swift, selected.definitions;
            @MainActor "macDefine(_ host: SessionView, _ term: String, _ node: UInt32, _ mount: UInt32) -> Bool" =>
                "host.define(term, node, mount)", "false";
        }
    }
    if selected.definitions {
        hooks! { swift, selected.tier2;
            @MainActor "macGlyphDefinition(_ view: NSView, _ term: String) -> Bool?" =>
                "(view as? MacGlyphTextView)?.define(term)", "nil";
        }
    }
    if !selected.character_ranges {
        swift.push_str("@inline(__always) func macCharacterRange(_ view: NSView?, _ location: NSPoint?) -> String { \"\" }\n");
    }
    let rows = selected.collects_menu_rows();
    let images = selected.archive_plan.images;
    swift_sources! { swift;
        images && (rows || selected.status_items) => [include_str!("../swift/MenuSymbol.swift")];
        rows && images => [include_str!("../../../apple/scene/MenuImage.swift")];
        rows && !images => ["func macRowSymbol(_ snapshot: Snapshot, _ id: UInt32) -> (NSImage?, String) { (nil, \"\") }\n\
             @inline(__always) func preferMenuImage(_ item: NSMenuItem, informative: Bool) {}\n"];
        rows => [
            include_str!("../../../apple/scene/MenuLabels.swift"),
            include_str!("../swift/MenuRow.swift")
        ] else r#"struct MacMenuRow {
  let title: String
  let nodeId: UInt32
  let enabled, destructive, checked: Bool
  @inline(__always) func item(_: Selector) -> NSMenuItem { NSMenuItem() }
}
"#;
    }
    let palettes = rows && images && selected.menu_palettes;
    let menu_groups = rows && selected.menu_groups;
    let toolbar_groups = selected.archive_plan.bar_groups && selected.nav_chrome;
    hooks! { swift, toolbar_groups;
        "macToolbarAnchor(_ toolbar: NSToolbar?, _ id: UInt32?, requireEnabled: Bool) -> NSToolbarItem?" => [r#"{
  guard let id, id != 0 else { return nil }
  return toolbar?.items.first { item in
    if item.tag == Int(id) { return true }
    guard let group = item as? NSToolbarItemGroup else { return false }
    return group.subitems.contains { $0.tag == Int(id) && (!requireEnabled || $0.isEnabled) }
  }
}"#], "toolbar?.items.first { $0.tag != 0 && $0.tag == id.map(Int.init) }";
    }
    if toolbar_groups || menu_groups || palettes {
        writeln!(
            swift,
            "let macHorizontalGroup: UInt32 = {}",
            exact_scene::state::HORIZONTALGROUP
        )
        .unwrap();
    }
    swift_sources!(swift; toolbar_groups || menu_groups => [include_str!("../swift/ButtonGroups.swift")]);
    if toolbar_groups {
        writeln!(
            swift,
            "let macCompactGroup: UInt32 = {}",
            exact_scene::state::COMPACTGROUP
        )
        .unwrap();
        swift.push_str(include_str!("../swift/ToolbarGroups.swift"));
    } else if selected.has_window_registry() {
        swift.push_str("struct MacToolbarGroup: Equatable {\n  @inline(__always) func item(_: MacToolbarHost, _: MacToolbarHost.ItemSpec) -> NSToolbarItem? { nil }\n}\n");
    }
    if palettes {
        swift.push_str(include_str!("../swift/MenuPalettes.swift"));
    } else if selected.has_menu_host() {
        swift.push_str("@inline(__always) func macMenuPalettes(_ scene: Snapshot, _ owner: UInt32, _ menu: NSMenu) {}\n");
    }
    hooks! { swift, menu_groups;
        "macGroupEnabled(_ scene: Snapshot, _ id: UInt32) -> Bool" => [r#"{
  guard let node = scene.node(id), node.width > 0 || node.height > 0 else { return false }
  return node.flags & SceneFlag.disabled == 0 && !scene.inert(id)
    && snapshotEffectRow(scene, id)?.interactive != 0
}"#], "false";
        "macGroupRow(_ scene: Snapshot, _ id: UInt32) -> MacMenuRow?" => [r#"{
  guard scene.role(id) == .group, let group = macButtonGroup(scene, id) else { return nil }
  let enabled = macGroupEnabled(scene, id) && scene.children(id).contains {
    !scene.displayNone($0) && macGroupEnabled(scene, $0)
  }
  return MacMenuRow(title: group.title, nodeId: id, enabled: enabled, destructive: false, checked: false)
}"#], "nil";
    }
    hooks! { swift, rows;
        "macSubmenu(_ snapshot: Snapshot, _ id: UInt32) -> UInt32?" => [r#"{
  macInvokedMenu(snapshot, id) ?? macGroupRow(snapshot, id)?.nodeId
}"#], "nil";
        "macInvokedMenu(_ snapshot: Snapshot, _ id: UInt32) -> UInt32?" => [r#"{
  guard let inv: ExactSceneInvocation = snapshot.row(id, .invocation),
    inv.command == 4 || inv.command == 6, snapshot.role(inv.target) == .menu
  else { return nil }
  return inv.target
}"#], "nil";
        r#"collectAppContextMenuItems(
  _ snapshot: Snapshot, _ menuId: UInt32, submenus: Bool = false, nodes: [UInt32]? = nil
) -> [MacMenuRow]"# => [r#"{
  var items: [MacMenuRow] = []
  let grouped = macMenuGroups && snapshot.role(menuId) == .group
  let active = !grouped || macGroupEnabled(snapshot, menuId)
  let nodes = nodes ?? snapshot.subtree([menuId])
  // A submenu can be authored inside the menu that opens it.
  var nested = submenus ? Set(nodes.compactMap { macInvokedMenu(snapshot, $0) }) : []
  for sub in nodes where sub != menuId {
    let parent = UInt32(exactly: snapshot.parent(sub))
    if snapshot.displayNone(sub) || nested.contains(sub) || parent.map({ $0 != menuId && nested.contains($0) }) == true {
      nested.insert(sub)
      continue
    }
    guard let sn = snapshot.node(sub) else { continue }
    let role = snapshot.role(sub)
    let part: ExactSceneDialogPart? = snapshot.row(sub, .dialogpart)
    if role == .separator {
      items.append(MacMenuRow(title: "-", nodeId: 0, enabled: false, destructive: false, checked: false))
      continue
    }
    if role == .group, let group = macGroupRow(snapshot, sub) {
      items.append(group)
      nested.insert(sub)
      continue
    }
    guard part?.part == 4 || role == .menuitem || role == .menuitemcheckbox || role == .menuitemradio else { continue }
    let name = snapshot.name(sub).trimmingCharacters(in: .whitespacesAndNewlines)
    let fallback = name.isEmpty ? snapshot.text(sub) : name
    let (title, subtitle) = menuLabels(snapshot, sub, fallback: fallback, hidden: snapshot.displayNone)
    let (image, alt) = macRowSymbol(snapshot, sub)
    let labelled = !name.isEmpty && (snapshot.row(sub, .label) as ExactSceneLabel?) != nil
    let label = labelled ? name : menuName(alt, title, subtitle)
    let authored: ExactSceneAuthored? = snapshot.row(sub, .authored)
    items.append(MacMenuRow(
      title: title.isEmpty ? "Action" : title, subtitle: subtitle,
      label: label.isEmpty ? nil : label,
      image: image, informative: !alt.isEmpty, nodeId: sub,
      enabled: grouped ? active && macGroupEnabled(snapshot, sub)
        : (sn.flags & SceneFlag.disabled) == 0 && !snapshot.inert(sub),
      destructive: (part?.style ?? 0) == 2,
      checked: ((authored?.state ?? 0) & macChoiceMask) != 0))
  }
  return items
}"#], "[]";
    }
}
