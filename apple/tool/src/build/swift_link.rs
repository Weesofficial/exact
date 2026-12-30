//! Swift compiler invocation assembly, linker flags, and executable verification
//! helpers extracted from `build.rs`.
use super::reader::Reader;
use super::*;
use exact_core_plan::{handles, BindingKey, Mounts};
use exact_plan::{NodesRow, Plan};
use exact_schema::StyleId::{FontFamily, FontSize, LineHeight, TextBoxTrim};

mod macos_release;
pub use macos_release::compile_macos_release;
use macos_release::*;
mod product;
use product::*;
pub(super) use product::{
    app_code_build, entitle_simulator, link_extension, SimulatorEntitlements,
};

impl core_product::Selected {
    fn has_intent_parameters(&self) -> bool {
        self.tools.is_some() || self.activity_presses
    }
}

impl crate::admit::Playback {
    pub(super) fn now_playing(self) -> bool {
        self.background && self.exclusive
    }

    pub fn swift(self) -> String {
        // AVPlayer's automatic policy can continue an audio-only file in a video element.
        let video_policy = self.video_policy || self.background || self.picture;
        let mut out = format!("enum MediaPlayback {{\n  static let background = {}\n  static let mix = {}\n  static let videoPolicy = {}\n  static let audioPart = {}\n  static let audioReports = {}\n  static let audioBuffering = {}\n  static let remoteSeek = {}\n  static let audioTicks = {}\n  static let videoSeeked = {}\n  static let videoTicks = {}\n  static let audioLevel = {}\n}}\n",
            self.background, !self.exclusive, video_policy, self.audio_part, self.audio_reports, self.audio_buffering, self.remote_seek, self.audio_ticks, self.video_seeked, self.video_ticks, self.audio_level);
        crate::swift_sources! { out;
            self.now_playing() => [include_str!("../../../video/NowPlaying.swift")]
            else "import AVFoundation
struct StoryPlayback {
  func source(_ raw: String, _ flags: UInt32) -> String { raw }
  func follow(_ player: AVPlayer?) {}
  func allowSeeking(_ enabled: Bool, _ seek: @escaping (Double, Bool) -> Void) {}
}
";
            self.now_playing() && self.artwork => [include_str!("../../../video/NowPlayingArtwork.swift")];
            self.now_playing() && !self.artwork => ["import MediaPlayer
struct NowPlayingArtwork {
  func at(_ address: String, retry: Bool = false, loaded: () -> Void) -> MPMediaItemArtwork? { nil }
}
"];
        }
        out
    }
}

impl swift_hooks::SwiftHooks {
    pub(super) fn link_dialog_fields(&self, bridge: &mut String, sources: &mut Vec<PathBuf>) {
        if self.apple_backdrop {
            *bridge += "#define EXACT_APPLE_BACKDROP 1\n";
        }
        if self.popover_side {
            *bridge += "#define EXACT_POPOVER_SIDE 1\n";
        }
        self.link_popover_sources(sources);
    }

    pub(super) fn link_popover_sources(&self, sources: &mut Vec<PathBuf>) {
        if self.popover_side {
            sources.swift(self.alerts, "swift/PopoverSide");
            sources.swift(self.alerts && self.popover_anchor, "controls/PopoverAnchor");
            sources.swift(self.alerts && self.popover_rect, "controls/PopoverRect");
            sources.swift(self.alerts && self.popover_range, "controls/PopoverRange");
        }
    }

    pub(super) fn link_background_layers(&self, bridge: &mut String, sources: &mut Vec<PathBuf>) {
        if self.background_layers {
            *bridge += "#define EXACT_BACKGROUND_LAYERS 1\n";
            sources.swift(!self.canvas, "gradient/BackgroundLayers");
        }
    }

    pub(super) fn emit_media_hooks(&self, out: &mut String) {
        use std::fmt::Write;
        if self.video || self.playback.audio {
            out.push_str(&self.playback.swift());
            let kind = match (self.playback.audio, self.video) {
                (true, true) => "view.audioType(id) ?? SceneVideoView.self",
                (true, false) => "SceneAudioView.self",
                _ => "SceneVideoView.self",
            };
            let on_audio = |body: &'static str| if self.playback.audio { body } else { "" };
            let on_video = |body: &'static str| if self.video { body } else { "" };
            let sync = on_audio("view.syncAudio(id)\n");
            let stop = on_audio("(child as? SceneAudioView)?.stop()\n");
            let dispose = on_audio(
                "for case let audio as SceneAudioView in view.views.values { audio.stop() }\n",
            );
            writeln!(out, "@MainActor @inline(__always) func videoViewType(_ view: SessionView, _ id: UInt32) -> UIView.Type? {{ {kind} }}
@MainActor @inline(__always) func videoFace(_ view: SessionView, _ id: UInt32) {{ {sync}{} }}
@MainActor @inline(__always) func retireVideo(_ view: SessionView, _ child: UIView, keepingDisplay: Bool) {{ {stop}{} }}
@MainActor @inline(__always) func disposeVideoViews(_ view: SessionView) {{ {dispose}{} }}
@MainActor @inline(__always) func resetRecycledVideo(_ view: SessionView, _ child: UIView) {{ {stop}{} }}",
                on_video("view.syncVideoFace(id)"),
                on_video("view.retireVideoView(child, keepingDisplay: keepingDisplay)"),
                on_video("view.disposeAllVideoViews()"),
                on_video("view.resetRecycledVideoView(child)")).unwrap();
        }
        if self.video {
            out.push_str(
                "@MainActor @inline(__always) func clipVideoCornersHook(_ view: SessionView, _ id: UInt32, _ layer: CALayer?) { view.clipVideoCorners(id, layer) }\n\
                 @MainActor @inline(__always) func isVideoViewHook(_ view: SessionView, _ child: UIView) -> Bool { child is SceneVideoView }\n",
            );
        }
    }

    pub(super) fn emit_scroll_links(&self, out: &mut String) {
        crate::swift_sources! { out;
            self.typography => ["@inline(__always) func isScrollLabel(_ type: UIView.Type) -> Bool { type == PlatformLabel.self || type == PlainTypographyLabel.self }\n"]
                else "@inline(__always) func isScrollLabel(_ type: UIView.Type) -> Bool { type == PlatformLabel.self }\n";
            self.owner.scroll_drag_start => [include_str!("../../../scroll/DragStart.swift")];
            self.owner.scroll_drag_end && !self.snap => [r#"extension SessionView {
  @objc func scrollViewWillEndDragging(
    _ scroll: UIScrollView, withVelocity velocity: CGPoint,
    targetContentOffset target: UnsafeMutablePointer<CGPoint>
  ) {
    projectScrollDrag(self, scroll, velocity, target.pointee)
  }
}
"#];
            self.scroll && self.scrolls_left => [include_str!("../../../swift/LeftwardScrolls.swift")]
                else include_str!("../../../swift/NoLeftwardScrolls.swift");
            !self.snap => ["struct SnapRests {
  @inline(__always) init(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {}
  @inline(__always) func restart(_ renewed: [UInt32]) {}
  @inline(__always) func restore(_ host: SessionView, _ snapshot: Snapshot) {}
}
"];
            self.scroll && self.native_hints => [
                include_str!("../../../swift/ScrollPositionAxes.swift"),
                include_str!("../../../swift/ScrollPosition.swift")
            ] else "struct ScrollPositionWrites {
  @inline(__always) init(_ revision: Revision, _ snapshot: Snapshot, replacing ids: [UInt32]) {}
  @inline(__always) func apply(to host: SessionView) {}
}
";
        }
    }

    pub(super) fn select_appearance(
        &self,
        plan: &Plan,
        required: bool,
        sources: &mut Vec<PathBuf>,
    ) -> bool {
        sources.swift(self.pointer_titles, "tooltips/PointerTips");
        let enabled = required
            || self.pointer_titles
            || self.apple_backdrop
            || self.colour_scopes
            || self.file_drops
            || self.hover
            || self.pointer_events
            || self.context_events
            || self.material
            || self.transform
            || self.gestures
            || exact_core_plan::shared_elements(plan)
            || selection::appearance(plan)
            || selection::focus_look(plan);
        sources.swift(enabled, "swift/Style");
        sources.swift(enabled && self.scroll_edge, "scroll-edge/ScrollGround");
        enabled
    }

    pub(super) fn select_foreground_blur(
        &self,
        plan: &Plan,
        universal: bool,
        out: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        let blur = universal || exact_core_link::plan_uses_foreground_blur(plan);
        sources.swift(blur, "foreground/ForegroundBlur");
        sources.swift(blur && self.tier2_text, "foreground/BlurredGlyphTextView");
        crate::swift_sources! { out;
            blur && self.images => ["extension SceneImageView: ImageBlurSurface {}\n"];
            blur && !self.tier2_text => ["@MainActor @inline(__always) func foregroundGlyphType(_ base: UIView.Type) -> UIView.Type { base }\n"];
            blur => ["@MainActor func foregroundTextType(_ host: SessionView, _ id: UInt32, _ base: UIView.Type) -> UIView.Type { host.blurLabelType(id, base) }\n@MainActor func applyForegroundBlur(_ host: SessionView, _ id: UInt32) { host.configureBlurLabel(id) }\n"]
                else "@MainActor @inline(__always) func foregroundTextType(_ host: SessionView, _ id: UInt32, _ base: UIView.Type) -> UIView.Type { base }\n@MainActor @inline(__always) func applyForegroundBlur(_ host: SessionView, _ id: UInt32) {}\n";
        }
    }
}

pub(super) fn select_system_bars(sources: &mut Vec<PathBuf>, plan: &Plan, reloadable: bool) {
    let bars = reloadable || exact_apple_stamp::classify::system_bars(plan);
    sources.swift(bars, "system-bars/SystemBars");
}

// The system face fits in 1.2 em. A named face can supply different metrics at
// runtime. A length inherited by a child, or by a run of a text with a size of its own, can meet a
// different font size.
fn needs_ink_edges(plan: &Plan, mounts: &Mounts) -> bool {
    use exact_core_link::parse_style;
    use exact_core_plan::StyleValue::{Auto, Em, Factor, Length};
    use exact_core_plan::{binding_closed_values, literal_value, node_bindings, Declaration::Set};
    let is_text = |node: &NodesRow| node.node_type == exact_schema::NodeType::Text as u8;
    let sized_run = plan.nodes.iter().any(|node| {
        let inside_text = || {
            mounts
                .ancestors(&node)
                .iter()
                .any(|&id| is_text(&plan.node(id)))
        };
        is_text(&node) && node_bindings(plan, &node).any(|b| b.is_style(FontSize)) && inside_text()
    });
    let custom = plan.bindings.iter().any(|b| b.is_style(FontFamily));
    let fits = |ratio: f32| (!custom && ratio >= 1.2).then_some(());
    plan.nodes.iter().any(|node| {
        let keeps = is_text(&node) && !sized_run;
        let styles = |id| node_bindings(plan, &node).filter(move |b| b.is_style(id));
        styles(LineHeight).any(|b| {
            binding_closed_values(plan, &b, |v| match parse_style(plan, &b, &v)? {
                Set(Auto) => Some(()),
                Set(Factor(bits)) => fits(f32::from_bits(bits)),
                // Room between lines, which keep the height of their font.
                Set(Length(room)) if room < 0 => Some(()),
                Set(Em(bits)) if keeps => fits(f32::from_bits(bits)),
                Set(Length(height)) if keeps => {
                    let mut sizes = styles(FontSize);
                    let size = sizes.next()?;
                    let value = literal_value(plan, &size)?;
                    match (parse_style(plan, &size, &value)?, sizes.next()) {
                        (Set(Length(px)), None) => fits(height as f32 / px as f32),
                        _ => None,
                    }
                }
                _ => None,
            })
            .is_none()
        })
    })
}

pub(super) fn vertical_sources(sources: &mut Vec<PathBuf>, enabled: bool) {
    if enabled {
        sources.group("vertical", &["VerticalText", "UIKitColumns"]);
    }
}

/// `reload` is the host of a plan that can change. It has images and hover only if it links them.
pub(super) fn text_sources(
    sources: &mut Vec<PathBuf>,
    text_styles: bool,
    typography: bool,
    plan: &Plan,
    reload: Option<&swift_hooks::SwiftHooks>,
) -> (bool, bool) {
    let reloadable = reload.is_some();
    if text_styles {
        let sizing = swift(typography, "TextMeasureTypography", "TextMeasureLabel");
        let measuring = ["TextStyle", "TextMeasurement", "FittingWidth", sizing];
        sources.group("swift", &measuring);
    }
    let mut cache = Default::default();
    let mounts = Mounts::new(plan, &mut cache);
    let pressed = exact_core_plan::atom_press(plan);
    let rooms = reloadable || exact_core_plan::pads_runs(plan);
    let symbols = reload.is_some_and(|h| h.images) || exact_core_plan::symbol_runs(plan);
    if typography {
        vertical_sources(sources, reloadable || selection::vertical_text(plan));
        let markdown = reloadable || selection::markdown_labels(plan);
        let trim = reloadable || plan.bindings.iter().any(|b| b.is_style(TextBoxTrim));
        sources.push(root().join("apple/swift/Typography.swift"));
        sources.swift(markdown, "scene/MarkdownWire");
        sources.swift(markdown, "fonts/MarkdownText");
        if exact_core_plan::atom_faces(plan) {
            sources.group("fonts", &["AtomPill", "AtomText"]);
            sources.push(root().join(ATOM_PRESS[usize::from(pressed)]));
        }
        sources.swift(rooms, "fonts/RunRoom");
        if reloadable || exact_core_plan::text_language(plan) {
            sources.swift(true, "fonts/TextLanguage");
            sources.swift(true, "swift/LabelLanguage");
        }
        sources.swift(symbols, "fonts/RunSymbol");
        sources.swift(
            rooms || exact_core_plan::atom_faces(plan),
            "fonts/ShownWords",
        );
        sources.swift(
            reloadable || needs_ink_edges(plan, &mounts),
            "fonts/LineHeight",
        );
        let numerals = reloadable || selection::numerals(plan);
        if numerals {
            sources.group("numerals", &["NumericText", "NumericLabel"]);
        }
        sources.swift(trim || numerals, "swift/TextBox");
        sources.swift(reloadable || selection::line_room(plan), "fonts/LineRoom");
        sources.swift(
            reloadable || selection::grouped_labels(plan),
            "fonts/GroupedLabel",
        );
    }
    let hovered = reload.is_some_and(|h| h.hover) || selection::appkit::hovered_runs(plan);
    let inline = reloadable
        || hovered
        || symbols
        || pressed
        || exact_core_link::plan_uses_inline_controls(plan);
    let standalone = reloadable || exact_core_plan::plan_uses_text_control(&mounts);
    sources.swift(standalone, "controls/TextControl");
    let pills = reloadable || selection::appkit::inline_pills(plan);
    sources.swift(pills, "fonts/InlinePill");
    sources.swift(pills, "fonts/PillShape");
    sources.swift(inline, "selection/InlineControls");
    sources.swift(hovered, "hover/InlineHover");
    sources.swift(pressed, "selection/AtomControl");
    if inline || pills {
        link_label_layout(sources);
    }
    (inline, standalone)
}

/// What a pill's row says of a press, without and with an app that hears one.
const ATOM_PRESS: [&str; 2] = [
    "apple/fonts/NoAtomPress.swift",
    "apple/fonts/AtomPress.swift",
];

pub(super) fn link_label_layout(sources: &mut Vec<PathBuf>) {
    let layout = root().join("apple/swift/TextSelectionLayout.swift");
    if !sources.contains(&layout) {
        sources.push(layout);
    }
}

/// A menu or hover over text needs layout only if the app reads the character.
pub(super) fn context_sources(
    sources: &mut Vec<PathBuf>,
    hooks: &swift_hooks::SwiftHooks,
    character: bool,
    tier2: bool,
) {
    sources.swift(hooks.pointer_events, "swift/PointerInput");
    sources.swift(
        hooks.pointer_events && hooks.pointer_samples,
        "pointer/PointerSamples",
    );
    sources.swift(hooks.context_events, "swift/ContextClick");
    sources.swift(hooks.context_events && hooks.gestures, "motion/OwnHold");
    if (hooks.context_events || hooks.hover_pointer) && character {
        sources.swift(true, "selection/CharacterRange");
        sources.swift(tier2, "selection/GlyphCharacter");
        link_label_layout(sources);
    }
}

pub(super) const REFRESH_HOOKS: &str = "\
@MainActor @inline(__always) func refreshFaceHook(_ view: SessionView, _ id: UInt32) { view.syncRefresh(id) }
@MainActor @inline(__always) func flushPendingBeginRefreshingHook(_ view: SessionView) { view.flushPendingBeginRefreshing() }
@MainActor @inline(__always) func beginRefreshPostedTurnHook(_ view: SessionView) -> UInt64 { view.beginRefreshPostedTurn() }
@MainActor @inline(__always) func reconcileRefreshHost(_ view: SessionView, _ turn: UInt64) { view.reconcileRefresh(completedTurn: turn) }
@MainActor @inline(__always) func retireRefreshHook(_ view: SessionView, _ id: UInt32, _ child: UIView, _ keepingDisplay: Bool) { view.retireRefresh(id, child, keepingDisplay: keepingDisplay) }
@MainActor @inline(__always) func resetRecycledRefreshHook(_ view: SessionView, _ id: UInt32, _ child: UIView) { view.resetRecycledRefresh(id, child) }
@MainActor @inline(__always) func closeRefreshHost(_ view: SessionView) { view.detachRefreshHost() }
@MainActor @inline(__always) func isRefreshControlHook(_: SessionView, _ view: UIView) -> Bool { view is UIRefreshControl }
@MainActor @inline(__always) func hasRefreshControl(_: SessionView, _ scroll: UIScrollView) -> Bool { scroll.refreshControl != nil }
";

/// `Switch.swift`'s hooks. The nearest authored `accent-color` tints the on track, and
/// `auto` keeps the system's; a product without colour scopes reads none.
pub(super) fn switch_hooks(colour_scopes: bool) -> String {
    let accent = if colour_scopes {
        "var at = Int64(id); while at >= 0 { if let scope: ExactSceneColourScope = snapshot.row(UInt32(at), .colourscope), let accent = SceneScopeAccent(rawValue: scope.accent), accent != .inherit { return accent == .rgba ? packedControlColour(scope.light, scope.dark) : nil }; at = snapshot.parent(at) }; return nil"
    } else {
        "nil"
    };
    format!(
        "extension SessionView {{ func switchAccent(_ snapshot: Snapshot, _ id: UInt32) -> UIColor? {{ {accent} }} }}
"
    )
}

impl swift_hooks::SwiftHooks {
    pub(super) fn needs_shown_input(&self, dialogs: bool) -> bool {
        dialogs
            || self.canvas_capture
            || self.file_drops
            || self.native_views
            || self.reader.is_some()
            || self.playback.reports()
            || self.pointer_events
            || self.context_events
    }

    pub(super) fn reads_input_rows(&self) -> bool {
        self.press_detail
            || self.alerts
            || self.hrefs
            || self.file_drops
            || self.hover
            || self.pointer_events
            || self.context_events
            || self.refresh
            || self.input_controls()
    }

    /// Presenters on the main thread read rows of the native scene catalogue.
    pub(super) fn reads_native_rows(&self) -> bool {
        self.reads_input_rows()
            || self.box_shadow
            || self.motion
            || self.native_tab_bar
            || self.visual_effects
            || self.snap
            || self.viewport
            || self.gestures
            || self.video
            || self.reader.is_some()
            || self.select_control
            || self.scroll_edge
    }

    /// Whether the app has a control that takes a value, other than a field or a `select`.
    pub(super) fn input_controls(&self) -> bool {
        self.slider
            || self.stepper
            || self.color_well
            || self.switch_control
            || self.checkbox
            || self.file_picker
            || self.date_picker.any()
    }

    pub(super) fn needs_native_hints(&self, plan: &Plan) -> bool {
        self.reads_native_rows()
            || self.surface_events
            || self.padded_fields
            || self.native_views
            || self.material
            || self.transform
            // Keyboard and pointer paint both read the resting transform.
            || selection::focus_look(plan)
            || exact_core_link::plan_uses_button_face(plan)
    }
}

pub(super) fn select_opt_in_hosts(
    plan: &Plan,
    app_dir: &Path,
    canvas: bool,
    resident: bool,
    dynamic_core: bool,
    sources: &mut Vec<PathBuf>,
    own: &core_product::Selected,
) -> Result<swift_hooks::SwiftHooks> {
    use exact_core_link as link;
    let reloadable = resident || dynamic_core;
    let host = |used: bool, name: &str| -> Result<bool> {
        reject_if!(canvas && used => crate::admit::canvas_conflict(name).into());
        Ok(!canvas && (resident || used))
    };
    sources.swift(own.config.list_selection, "list-selection/ListSelection");
    let edit = selection::list_edit(plan);
    sources.swift(edit, "list-selection/ListEdit");
    sources.swift(
        edit || exact_core_plan::lists::uses_paste(plan),
        "list-selection/ListClipboard",
    );
    sources.swift(
        native_views::local::pastes_private_items(plan),
        "scene/PrivatePaste",
    );
    sources.swift(own.config.modal_panels, "controls/ModalPanels");
    let material = dynamic_core || link::plan_uses_material(plan);
    let video = host(link::plan_uses_video(plan), "<video>")?;
    let controls = video && (resident || link::plan_uses_video_controls(plan));
    sources.swift(own.config.playback.audio, "video/Audio");
    sources.swift(own.config.playback.audio, "video/AudioPlayer");
    sources.swift(own.config.playback.audio_reports, "video/AudioReports");
    sources.swift(own.config.playback.audio_level, "video/AudioLevel");
    sources.swift(own.config.playback.video_start, "video/VideoStart");
    sources.swift(video, "video/VideoResolution");
    sources.swift(video, "video/VideoView");
    sources.swift(own.config.playback.video_seek, "video/VideoSeek");
    sources.swift(own.config.playback.video_reports, "video/VideoReports");
    sources.swift(own.config.playback.video_reports, "video/VideoReportsUIKit");
    sources.swift(own.config.playback.poster, "video/VideoPoster");
    sources.swift(
        own.config.playback.poster && controls,
        "video/VideoPosterControls",
    );
    sources.swift(own.config.playback.poster, "video/VideoPosterUIKit");
    sources.swift(own.config.playback.part, "video/VideoPart");
    sources.swift(own.config.playback.picture, "video/VideoPicture");
    sources.swift(own.config.playback.picture, "video/VideoPictureUIKit");
    sources.swift(
        own.config.playback.picture && exact_core_plan::native_tables::automatic_picture(plan),
        "video/VideoAutomatic",
    );
    sources.swift(controls, "video/PlaybackControls");
    let app_accent = link::app_accent(plan);
    let button = reloadable || selection::native(plan, "Button");
    let mut hooks = swift_hooks::SwiftHooks {
        resident,
        canvas,
        tier2_text: own.is_tier2(),
        uniform: own.config.uniform,
        video,
        reader_edges: own.config.reader_edges,
        reader: own.config.reader.then(|| Reader::select(plan)).flatten(),
        playback: own.config.playback,
        apple_backdrop: own.config.apple_backdrop,
        popover_side: own.config.popover_side,
        popover_anchor: own.config.popover_anchor,
        popover_rect: own.config.popover_rect,
        popover_range: reloadable || exact_core_plan::native_tables::popover_range(plan),
        box_transforms: own.config.box_transforms,
        list_transitions: own.config.list_transitions,
        background_layers: own.config.background_layers,
        pane_choice: own.config.pane_choice,
        button,
        destructive_button: reloadable || link::plan_uses_destructive_button(plan),
        app_accent,
        accent_follows_dial: link::accent_follows_dial(plan),
        window_tint: reloadable || app_accent.is_some(),
        native_views: own.packages.views,
        native_controllers: own.packages.may_embed_controller(),
        widget_back: !canvas
            && (resident || exact_core_plan::back_guards_required(plan))
            && own.packages.may_supply_history()
            && (resident || selection::uikit_navigation_chrome(plan)),
        hatches: own.packages.has_hatches(),
        select_control: selection::select_control(plan, canvas, reloadable),
        sized_select: reloadable
            || selection::sized_control(plan, exact_schema::text::ControlSample::Select),
        live_options: reloadable || exact_core_plan::select_mounts(plan).next().is_some(),
        option_groups: reloadable || exact_core_plan::option_groups(plan).next().is_some(),
        option_lines: reloadable || exact_core_plan::option_lines(plan).next().is_some(),
        slider: selection::slider(plan, canvas, reloadable),
        stepper: selection::stepper(plan, canvas, reloadable),
        color_well: selection::color_well(plan, canvas, reloadable),
        control_label: reloadable || selection::control_label(plan),
        switch_control: selection::switch_control(plan, canvas, reloadable),
        checkbox: !canvas && (reloadable || exact_core_plan::needs_checkbox(plan)),
        file_drops: !canvas && (reloadable || selection::file_drops(plan)),
        file_picker: selection::file_picker(plan, canvas, reloadable),
        picked_files: own.packages.picked_files && own.packages.calls,
        date_picker: selection::DatePickers::select(plan, canvas, reloadable),
        radio_segments: reloadable || selection::radio_segments(plan),
        material: host(material, "native glass/materials")?,
        uses_transform: selection::uses_box_transforms(plan),
        ..Default::default()
    };
    if let Some(reader) = &hooks.reader {
        reader.attach(own.config.document_commands, sources);
        sources.swift(own.config.reader_selection, "reader/ReaderSelection");
    }
    sources.swift(hooks.control_label, "controls/ControlLabel");
    sources.swift(hooks.radio_segments, "controls/RadioSegments");
    sources.swift(hooks.native_views, "native-views/NativeViewHost");
    sources.swift(hooks.widget_back, "native-views/WidgetBack");
    sources.swift(hooks.hatches, "native-views/HatchHost");
    sources.swift(hooks.select_control, "swift/Select");
    hooks.select_push =
        hooks.select_control && (reloadable || exact_core_plan::pushes_select(plan));
    sources.swift(hooks.select_push, "controls/NavigationPicker");
    hooks.select_wheel =
        hooks.select_control && (reloadable || exact_core_plan::select_wheel(plan));
    sources.swift(hooks.select_wheel, "select-wheel/WheelSelect");
    sources.swift(hooks.slider || hooks.stepper, "swift/RangeSteps");
    sources.swift(hooks.slider, "swift/Slider");
    sources.swift(hooks.stepper, "swift/Stepper");
    hooks.slider_text = (reloadable && (hooks.slider || hooks.stepper))
        || exact_core_plan::needs_slider_text(plan)
        || exact_core_plan::own_spinbutton(plan);
    hooks.slider_neutral = hooks.slider && (reloadable || exact_core_plan::slider_neutral(plan));
    hooks.slider_thumbless =
        hooks.slider && (reloadable || exact_core_plan::slider_thumbless(plan));
    hooks.slider_limits = hooks.slider && (reloadable || exact_core_plan::slider_limits(plan));
    let suggests = |kind| !canvas && (reloadable || exact_core_plan::suggests(plan, kind));
    let fields = suggests(exact_core_plan::SuggestionKind::Text);
    sources.swift(hooks.date_picker.multiple, "calendar/MultipleDates");
    hooks.date_suggestions = suggests(exact_core_plan::SuggestionKind::Date);
    hooks.slider_marks = hooks.slider && suggests(exact_core_plan::SuggestionKind::Range);
    hooks.suggestions = fields || hooks.date_suggestions || hooks.slider_marks;
    sources.swift(hooks.slider_marks, "scene/SliderMarks");
    sources.swift(hooks.slider_marks, "controls/SliderTicks");
    sources.swift(fields, "search/FieldSuggestions");
    sources.swift(hooks.date_suggestions, "calendar/DateSuggestions");
    sources.swift(hooks.suggestions, "scene/Suggestions");
    sources.swift(hooks.checkbox, "checkbox/Checkbox");
    sources.swift(hooks.checkbox || hooks.switch_control, "controls/Toggle");
    sources.swift(hooks.switch_control, "swift/Switch");
    sources.swift(hooks.switch_control, "controls/SwitchSurround");
    sources.swift(hooks.switch_control, "controls/SwitchWidth");
    sources.swift(
        hooks.file_picker || hooks.date_picker.button() || hooks.color_well,
        "swift/PickerButton",
    );
    sources.swift(hooks.color_well, "scene/ColorChoice");
    sources.swift(hooks.color_well, "swift/ColorWell");
    let file_listener = |event| {
        hooks.file_picker
            && (reloadable
                || exact_core_plan::file_inputs(plan)
                    .any(|id| handles(plan, &plan.node(id), event)))
    };
    hooks.file_cancel = file_listener(exact_plan::EventKind::Cancel);
    hooks.file_folders = hooks.file_picker && (reloadable || exact_core_plan::folder_input(plan));
    sources.swift(hooks.file_folders, "scene/FileFolders");
    sources.swift(
        hooks.file_picker && !hooks.file_folders,
        "scene/FileFoldersStub",
    );
    hooks.file_photos = hooks.file_picker && (reloadable || exact_core_plan::photo_inputs(plan));
    sources.swift(hooks.file_photos, "scene/FilePhotos");
    hooks.file_error = file_listener(exact_plan::EventKind::Error);
    sources.swift(hooks.file_picker || hooks.file_drops, "scene/PickedFiles");
    sources.swift(hooks.file_drops, "motion/FileDrop");
    sources.swift(hooks.file_picker, "swift/FilePicker");
    sources.swift(hooks.date_picker.any(), "scene/PickerValue");
    sources.swift(hooks.date_picker.day, "swift/DatePicker");
    sources.swift(hooks.date_picker.wall_time(), "swift/TimePicker");
    sources.swift(hooks.date_picker.date_time, "swift/DateTimePicker");
    sources.swift(
        button
            || own.config.uikit.button_metrics
            || hooks.material
            || (hooks.radio_segments && hooks.window_tint),
        "glass/ButtonConfiguration",
    );
    sources.swift(hooks.material, "glass/GlassHost");
    let progressive = dynamic_core || link::plan_uses_progressive_blur(plan);
    hooks.progressive_blur = host(progressive, "progressive-blur")?;
    sources.swift(hooks.progressive_blur, "glass/ProgressiveBlur");
    swift_hooks::window_hooks::attach_effect_hosts(&mut hooks, plan, canvas, reloadable, sources);
    let (animations, motion) = crate::admit::uikit_motion(plan, canvas)?;
    hooks.motion = !canvas && (reloadable || motion);
    if hooks.motion {
        let tracks = ["KeyframeTracks", "MotionHost", "MotionKeyframes"];
        sources.group("motion", &tracks);
        hooks.shared_press = reloadable || plan.looks.iter().any(|look| look.follows_controls());
        sources.swift(hooks.shared_press, "motion/SharedPress");
        let (named, view) = if reloadable {
            (true, true)
        } else if animations {
            super::motion::timelines(plan)
        } else {
            (false, false)
        };
        hooks.view_timelines = view;
        hooks.scroll_timelines = named || view;
        hooks.drag_timelines = named
            && (reloadable
                || plan.bindings.iter().any(|b| {
                    b.is_style(exact_schema::StyleId::DragTimeline)
                        && b.direct_text(plan).is_none_or(|v| v.trim() != "none")
                }));
        sources.swift(hooks.scroll_timelines, "motion/TimelineNames");
        sources.swift(hooks.scroll_timelines, "motion/ScrollTimelines");
        sources.swift(hooks.view_timelines, "motion/ViewTimeline");
        sources.swift(hooks.view_timelines, "motion/UIKitTimeline");
        sources.swift(hooks.drag_timelines, "motion/DragTimeline");
        sources.swift(
            (reloadable || link::plan_uses_exits(plan))
                && (hooks.box_shadow || hooks.scroll_edge || selection::scroll_edge_bar(plan)),
            "motion/ShadowExit",
        );
        hooks.keyframe_shadows =
            hooks.box_shadow && (reloadable || super::motion::keyframe_shadows(plan));
        sources.swift(hooks.keyframe_shadows, "motion/ShadowKeyframes");
    }
    hooks.refresh =
        host(link::plan_uses_refresh(plan), "pull-to-refresh")? || (!canvas && dynamic_core);
    hooks.remote_tab_icons = !canvas && (resident || own.config.uikit.remote_tab_icons);
    let tabs = hooks.remote_tab_icons || link::plan_uses_native_tab_bar(plan);
    hooks.native_tab_bar = host(tabs, "native UITabBarController")? || (!canvas && dynamic_core);
    hooks.app_fonts = exact_apple_stamp::plist::collect_bundled_fonts(app_dir, plan);
    // The system faces have no line gap, also in italics and in the generic families.
    hooks.font_lines = reloadable || link::plan_uses_custom_fonts(plan);
    hooks.custom_fonts =
        hooks.font_lines || !hooks.app_fonts.is_empty() || link::plan_uses_font_typography(plan);
    hooks.numerals = reloadable || selection::numerals(plan);
    hooks.face_options = reloadable || selection::face_options(plan);
    hooks.inset_clip = reloadable || exact_core_plan::inset::inset_clip(plan);
    hooks.text_size_limit = reloadable || exact_core_plan::text_size_limit(plan);
    hooks.text_line_ink = reloadable || exact_core_plan::decoration_ink(plan);
    hooks.symbol_variants = reloadable || selection::symbol_variants(plan);
    hooks.middle_ellipsis = reloadable || selection::middle_ellipsis(plan);
    hooks.line_room = reloadable || selection::line_room(plan);
    sources.swift(hooks.refresh, "refresh/RefreshHost");
    sources.swift(hooks.inset_clip, "clip/InsetClip");
    sources.swift(hooks.inset_clip && hooks.button, "clip/ButtonClip");
    sources.swift(
        hooks.text_size_limit || own.config.uikit.button_metrics || selection::grouped_labels(plan),
        "text-size/TextSizeCategory",
    );
    sources.swift(hooks.text_size_limit, "text-size/TextSizeLimit");
    sources.swift(hooks.text_line_ink, "fonts/TextLineInk");
    sources.swift(hooks.native_tab_bar, "tabs/TabBarHost");
    sources.swift(hooks.native_tab_bar, "tabs/TabBarLayout");
    sources.swift(hooks.native_tab_bar, "tabs/TabAccessory");
    sources.swift(hooks.remote_tab_icons, "tabs/TabPhotos");
    let sidebar = hooks.native_tab_bar && (reloadable || link::plan_uses_sidebar_tabs(plan));
    sources.swift(sidebar, "tabs/SidebarTabs");
    hooks.tab_customization = sidebar && (reloadable || exact_core_plan::customizable_tabs(plan));
    sources.swift(hooks.tab_customization, "tabs/CustomizableTabs");
    let sections = sidebar && (reloadable || link::plan_uses_sidebar_sections(plan));
    let compact = hooks.native_tab_bar && (reloadable || exact_core_plan::compact_tabs(plan));
    sources.swift(sections, "tabs/SidebarSections");
    hooks.sidebar_content = sections && (reloadable || link::plan_uses_sidebar_content(plan));
    sources.swift(hooks.sidebar_content, "tabs/SidebarContent");
    sources.swift(sections || compact, "tabs/TabPages");
    sources.swift(compact, "tabs/CompactTabs");
    hooks.tab_placement =
        hooks.native_tab_bar && (reloadable || exact_core_plan::tab_placement(plan));
    sources.swift(hooks.tab_placement, "tabs/SeparateTab");
    hooks.compact_tabs = compact;
    let inert = hooks.native_tab_bar && (reloadable || super::prebuilt::authored_inert(plan));
    sources.swift(inert, "tabs/InertTabs");
    let menus = hooks.native_tab_bar
        && (reloadable || own.config.uikit.bar_menus && selection::tab_menus(plan));
    sources.swift(menus, "tabs/TabMenus");
    let presentation = hooks.native_tab_bar && (reloadable || selection::tab_presentation(plan));
    sources.swift(presentation, "tabs/TabPresentation");
    let visibility = presentation || hooks.sidebar_content;
    sources.swift(visibility, "tabs/SidebarVisibility");
    sources.sidebar_delegate(menus || visibility);
    let context = hooks.native_tab_bar && (reloadable || selection::tab_contexts(plan));
    let drops = hooks.native_tab_bar
        && (reloadable
            || selection::hrefs(plan)
                && selection::local_drops(plan)
                && selection::tab_drops(plan));
    sources.swift(drops, "tabs/TabDrops");
    sources.swift(menus || context || drops, "tabs/TabContext");
    sources.swift(hooks.custom_fonts, "fonts/FontsHost");
    sources.swift(hooks.font_lines, "fonts/NormalBox");
    sources.swift(hooks.font_lines, "fonts/NormalLine");
    Ok(hooks)
}

pub(super) fn frame_health(
    manifest: &contract::Manifest,
    shared_host: bool,
) -> Result<&'static str> {
    manifest
        .admit_frame_health_host(!shared_host)
        .map_err(Failure::check)?;
    Ok(if manifest.frame_health_core() {
        include_str!("../../../frame-health/FrameHealth.swift")
    } else {
        ""
    })
}

/// Resident templates and the reference executable have no per-app deployment target.
pub(super) fn deployment_target(
    simulator: bool,
    app: Option<&contract::Manifest>,
) -> Result<(String, String)> {
    use exact_apple_stamp::plist::{minimum_os, LINKED_MINIMUM as FLOOR};
    let minimum_os = match app {
        Some(manifest) => minimum_os(manifest, Some(FLOOR)).map_err(|error| error.to_string())?,
        None => FLOOR.into(),
    };
    Ok((triple(simulator, &minimum_os), minimum_os))
}

pub(super) fn triple(simulator: bool, minimum_os: &str) -> String {
    let suffix = if simulator { "-simulator" } else { "" };
    format!("arm64-apple-ios{minimum_os}{suffix}")
}

pub(super) fn bridge_flags(
    hooks: &swift_hooks::SwiftHooks,
    geometry: bool,
    admission: bool,
) -> [(bool, &'static [&'static str]); 5] {
    [
        (geometry, &["-Xcc", "-DEXACT_GEOMETRY_OBSERVERS"]),
        (hooks.images, SWIFT_IMAGES),
        (hooks.vectors, SWIFT_VECTORS),
        (hooks.native_hints, SWIFT_NATIVE_HINTS),
        (admission, SWIFT_SCENE_ADMISSION),
    ]
}

pub(super) fn captured_defines(captured: Option<CapturedInputs>) -> [(bool, &'static str); 3] {
    [
        (captured.is_some(), "CAPTURED_SESSION"),
        (captured.is_some_and(|i| i.clock), "CAPTURED_CLOCK"),
        (captured.is_some_and(|i| i.shown), "CAPTURED_SHOWN"),
    ]
}

pub(super) fn presenter_bridge(
    own: &core_product::Selected,
    hooks: &swift_hooks::SwiftHooks,
    sources: &mut Vec<PathBuf>,
) -> String {
    let mut bridge = String::new();
    own.select_scene_fields(&mut bridge);
    hooks.link_dialog_fields(&mut bridge, sources);
    if hooks.box_transforms {
        bridge += "#define EXACT_BOX_TRANSFORMS 1\n";
        if hooks.list_transitions {
            bridge += "#define EXACT_LIST_TRANSITIONS 1\n";
        }
        sources.swift(true, "transform/BoxList");
        sources.swift(true, "transform/ListHit");
    }
    hooks.link_background_layers(&mut bridge, sources);
    bridge
}

pub(super) fn document_head(hooks: &swift_hooks::SwiftHooks, own: &core_product::Selected) -> bool {
    hooks.document_head || own.config.screen_requests()
}

pub(super) fn host_defines(
    hooks: &swift_hooks::SwiftHooks,
    flags: &SwiftFlags,
) -> impl IntoIterator<Item = (bool, &'static str)> {
    [
        (hooks.scroll, "SCROLL"),
        (flags.accessibility_hidden, "ACCESSIBILITY_HIDDEN"),
        (hooks.row_recycle, "REPORTS"),
        (hooks.clock, "CLOCK"),
        (hooks.heading, "HEADING"),
        (hooks.button, "BUTTON"),
        (hooks.reader.is_some(), "DOCUMENT_READER"),
        (
            hooks
                .reader
                .as_ref()
                .is_some_and(|r| !r.illustrations.is_empty()),
            "READER_ILLUSTRATIONS",
        ),
        (hooks.reader_edges, "READER_EDGES"),
        (hooks.select_control, "SELECT_CONTROL"),
        (hooks.field, "FIELD"),
        (flags.field_policy, "FIELD_POLICY"),
        (flags.field_input, "FIELD_INPUT"),
        (hooks.field_keys, "FIELD_KEYS"),
        (hooks.hover, "HOVER"),
        (hooks.appearance, "APPEARANCE"),
        (flags.box_paint, "BOX_PAINT"),
        (hooks.text_styles, "TEXT_STYLES"),
        (hooks.typography, "TYPOGRAPHY"),
        (hooks.native_hints, "NATIVE_HINTS"),
        (hooks.alerts, "ALERTS"),
        (flags.dialog_commands, "DIALOG_COMMANDS"),
        (flags.back_guards, "BACK_GUARDS"),
        (flags.prompt_fields, "PROMPT_FIELDS"),
        (hooks.visual_effects, "VISUAL_STYLE"),
        (hooks.snap, "SNAP"),
        (flags.nav_chrome, "NAV_CHROME"),
        (hooks.hrefs, "HREFS"),
        (hooks.viewport, "VIEWPORT"),
        (flags.landmarks, "LANDMARKS"),
        (flags.status_announcements, "STATUS_ANNOUNCEMENTS"),
        (flags.authored_inert, "AUTHORED_INERT"),
        (hooks.colour_scopes, "COLOUR_SCOPES"),
        (hooks.uniform, "UNIFORM"),
        (hooks.tabs_acceptance, "TABS_ACCEPTANCE"),
        (hooks.images, "IMAGES"),
        (hooks.remote_tab_icons, "REMOTE_TAB_ICONS"),
        (hooks.tab_customization, "CUSTOMIZABLE_TABS"),
        (flags.image_control_hit, "IMAGE_CONTROL_HIT"),
        (hooks.vectors, "VECTORS"),
        (hooks.vector_acceptance, "VECTOR_ACCEPTANCE"),
        (hooks.vector_motion, "VECTOR_MOTION"),
        (hooks.vector_loops, "VECTOR_LOOPS"),
        (hooks.accessibility, "ACCESSIBILITY"),
        (hooks.test_identifiers, "TEST_IDENTIFIERS"),
        (hooks.window_host, "NAVIGATION"),
        (flags.routed_paint, "ROUTED_PAINT"),
    ]
}

#[derive(Debug, Default)]
pub(super) struct SwiftFlags {
    pub scene_admission: bool,
    pub field_change: bool,
    pub accessibility_hidden: bool,
    pub field_policy: bool,
    pub field_input: bool,
    pub box_paint: bool,
    pub dialog_commands: bool,
    pub back_guards: bool,
    pub prompt_fields: bool,
    pub nav_chrome: bool,
    pub landmarks: bool,
    pub status_announcements: bool,
    pub authored_inert: bool,
    pub image_control_hit: bool,
    pub routed_paint: bool,
}

pub(super) struct SwiftLinkInputs<'a> {
    pub share_code: Option<&'a share_target::ShareCode>,
    pub shared_host: bool,
    pub app: &'a str,
    pub app_dir: &'a Path,
    pub manifest: &'a contract::Manifest,
    pub out: &'a Path,
    pub bundle: &'a Path,
    pub executable: &'a Path,
    pub names: &'a publication::ProductNames,
    pub identifier: &'a str,
    pub versions: Option<(String, String)>,
    pub sdk_name: &'a str,
    pub sdk: &'a str,
    pub triple: &'a str,
    pub minimum_os: &'a str,
    pub combined_simulator: bool,
    pub jobs: Option<&'a SimulatorJobs>,
    pub swift_cache_root: &'a Path,
    pub archive_root: &'a Path,
    pub options: Options,
    pub platform: &'a str,
    pub flavor: &'a str,
    pub compile_only: bool,
    pub unused: bool,
    pub observed: bool,
    pub launch_marks: bool,
    pub launch_link: bool,
    pub multiple_scenes: bool,
    pub resident: Option<&'a prebuilt::Recipe>,
    pub canvas_product: Option<&'a canvas::CanvasProduct>,
    pub origin: Option<&'a origin::Origin>,
    pub probe: Option<origin_product::Probe<'a>>,
    pub selected_inputs: Option<captured_inputs::CapturedInputs>,
    pub app_worlds: &'a BTreeMap<String, String>,
    pub world_archive: Option<PathBuf>,
    /// The uniform renderer, for an app that chooses it.
    pub uniform: Option<PathBuf>,
    pub two_contacts: bool,
    pub delivery_json: Option<&'a [u8]>,
    pub auth: Option<&'a str>,
    pub own: &'a core_product::Selected,
    pub flags: SwiftFlags,
    pub hooks: swift_hooks::SwiftHooks,
    pub keyboard_host: bool,
    pub session_archive: Option<SessionArchive>,
    pub catalogue: &'a str,
    pub piece: &'static str,
}

pub(super) use exact_native_cache::swift::{incremental_jobs, SimulatorJobs};

fn diagnostic(jobs: &SimulatorJobs, mut error: Failure) -> Failure {
    if let Failure::Internal(text) = &mut error {
        jobs.restore_paths(text);
    }
    error
}

pub(super) fn optimized_module(name: &str, version: &str, sdk: &str, triple: &str) -> Vec<String> {
    module_command(name, version, sdk, triple, [SWIFT_OPTIMIZATION.into()])
}

/// The archive worker needs the line tables before either image is stripped.
pub(super) fn device_symbols(args: &mut Vec<String>, options: Options) -> Option<PathBuf> {
    if options.simulator || options.development {
        return None;
    }
    let path = std::env::var_os("EXACT_DEVICE_DSYM")?;
    args.push("-gline-tables-only".into());
    Some(path.into())
}

pub(super) fn save_dsym(executable: &Path, destination: &Path) -> Result<()> {
    let source = dsym_path(executable);
    match fs::rename(&source, destination) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            fs::create_dir(destination)?;
            resident::copy_dir(&source, destination, false)?;
            fs::remove_dir_all(source)?;
            Ok(())
        }
        Err(e) => Err(format!("preserve device dSYM: {e}").into()),
    }
}

pub(super) fn module_runtime(triple: &str) -> Vec<PathBuf> {
    let runtime = root().join("modules/apple-runtime");
    let mut files = vec![runtime.join("ExactModules.swift")];
    if triple.contains("-apple-ios") {
        files.push(runtime.join("ExactAudioHold.swift"));
    }
    files
}

pub(super) fn module_command(
    name: &str,
    version: &str,
    sdk: &str,
    triple: &str,
    flags: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut args = strings(&["swiftc", "-parse-as-library"]);
    args.extend(flags);
    // Give the audio owner its own archive member. A provider that uses only
    // CallContext must not pull AVFAudio into the executable.
    if name != "ExactModules" || !triple.contains("-apple-ios") {
        args.push("-whole-module-optimization".into());
    }
    args.extend(strings(&[
        "-swift-version",
        version,
        "-module-name",
        name,
        "-sdk",
        sdk,
        "-target",
        triple,
    ]));
    args
}

pub(super) fn emit_module(args: &mut Vec<String>, directory: &Path, name: &str) {
    args.extend(["-emit-module".into(), "-emit-module-path".into()]);
    let path = directory.join(format!("{name}.swiftmodule"));
    args.push(path.display().to_string());
}

pub(super) fn emit_interface(args: &mut Vec<String>, directory: &Path, name: &str) {
    args.push("-emit-module-interface-path".into());
    let path = directory.join(format!("{name}.swiftinterface"));
    args.push(path.display().to_string());
}

fn restrict_ios_exports(packages: &native_views::local::Packages, worlds: bool) -> bool {
    !has_app_swift(packages, false) && (!worlds || packages.selected())
}

fn ios_release_link_flags(
    packages: &native_views::local::Packages,
    out: &Path,
    worlds: bool,
) -> Result<(Vec<String>, Vec<String>)> {
    let exports = restrict_ios_exports(packages, worlds).then(|| packages.provider_archives(out));
    let (mut flags, hooks) = release_link_flags(true, exports.as_deref())?;
    // App code can reach a framework only by name, so its load command must stay.
    if exports.is_some_and(|archives| archives.is_empty()) {
        flags.extend(strings(&["-Xlinker", "-dead_strip_dylibs"]));
    }
    Ok((flags, hooks))
}

pub(super) fn compile_and_link(
    ctx: &SwiftLinkInputs<'_>,
    mut sources: Vec<PathBuf>,
    action: BuildAction<'_>,
) -> Result<Option<Product>> {
    let hooks = &ctx.hooks;
    let Options {
        simulator,
        development,
        reference,
    } = ctx.options;
    let mut bridge = presenter_bridge(ctx.own, hooks, &mut sources);
    if !reference {
        bridge += "#include \"Session.h\"\n#include \"Links.h\"\n";
    }
    if ctx.own.tools.is_some() {
        reject_if!(hooks.worker_engine || !ctx.own.config.uikit.app_intents => "App Intents require the window session archive");
        bridge += "uint8_t exact_session_tool(void *, uint32_t, uint32_t, uint32_t, const uint8_t *, size_t, double *, bool *);\n";
    }
    bridge += "#include \"Clock.h\"\n";
    if ctx.resident.is_some_and(|recipe| recipe.preview) {
        sources.push(root().join("apple/preview/PreviewDisplay.swift"));
        sources.push(root().join("apple/preview/PreviewFrame.swift"));
    }
    if ctx.resident.is_some() {
        bridge += &format!(
            "#include \"{}\"\n",
            root().join("apple/development/Host.h").display()
        );
    }
    if ctx.own.packages.calls || hooks.native_controllers {
        sources.push(root().join("apple/native-views/PresentationOwner.swift"));
        if hooks.alerts {
            sources.push(root().join("apple/native-views/DialogPresenter.swift"));
        }
    }
    if ctx.own.packages.calls {
        bridge.push_str(native_views::calls::HEADER);
        bridge.push_str("bool exact_app_modules_retire(void *, uint64_t);\n");
        if hooks.ibex_carrier {
            bridge.push_str(native_views::calls::WORKER);
            sources.push(root().join("apple/native-views/ModuleCarrier.swift"));
        }
    }
    if ctx.resident.is_some_and(|recipe| recipe.kind.calls()) {
        sources.push(root().join("apple/development/AppCalls.swift"));
        bridge += &format!(
            "#include \"{}\"\n",
            root().join("apple/development/AppCalls.h").display()
        );
    }
    if let Some(canvas) = ctx.canvas_product {
        bridge += "#include \"Canvas.h\"\n";
        bridge += &canvas::header();
        if canvas.configuration.images {
            bridge += "bool exact_canvas_waiting_on_mount(const void *);\n";
            bridge += "bool exact_canvas_image_sizes(void *, const void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t);\n";
        }
        sources.extend(
            ["CanvasPublication", "CanvasView", "ResidentCanvas"]
                .map(|name| root().join(format!("apple/canvas/swift/{name}.swift"))),
        );
    }
    world::attach(
        &root(),
        ctx.app_worlds,
        ctx.selected_inputs.is_some(),
        ctx.two_contacts,
        &mut bridge,
        &mut sources,
    );
    if hooks.surface_editor {
        bridge += surface::EDITOR_HEADER;
    }
    if hooks.canvas_capture {
        bridge += surface::CAPTURE_HEADER;
    }
    sdui::attach(&root(), hooks.sdui, &mut bridge, &mut sources);
    let packages = &ctx.own.packages;
    let names = ctx
        .names
        .with_resolved_module(|name| packages.has_module(name));
    let mut args = strings(&["--sdk", ctx.sdk_name]);
    args.extend(optimized_module(&names.module, "5", ctx.sdk, ctx.triple));
    args.push("-import-objc-header".into());
    args.push(ctx.out.join("Bridge.h").display().to_string());
    let separate = (development || ctx.own.module_host)
        && !ctx.compile_only
        && !hooks.sdui
        && ctx.resident.is_none()
        && ctx.canvas_product.is_none()
        && !ctx.own.activity_presses
        && packages.can_reuse_host();
    source_paths(&mut args, ctx.swift_cache_root, ctx.sdk);
    let mut link = Vec::new();
    if separate {
        link.extend(strings(&[
            "--sdk",
            ctx.sdk_name,
            "swiftc",
            "-sdk",
            ctx.sdk,
            "-target",
            ctx.triple,
        ]));
    }
    paths::link_paths(if separate { &mut link } else { &mut args });
    let combined = simulator
        && !separate
        && !ctx.compile_only
        && ctx.manifest.json.get("controls").is_none()
        && !ctx.own.has_intent_parameters()
        && ctx.own.placed_widgets.is_none();
    let incremental = if combined && ctx.combined_simulator {
        let help = run("xcrun", &strings(&["swiftc", "-help-hidden"]))?;
        help.split_whitespace()
            .any(|f| f == "-enable-incremental-file-hashing")
    } else {
        if combined && ctx.own.is_core() {
            args.extend(native_views::reuse::cache_flags(ctx.out)?);
        }
        false
    };
    let clipboard = ctx.own.config.clipboard_writer;
    let mut attach = |adapter: clipboard::Adapter| {
        adapter.attach(
            ctx.out,
            ctx.sdk,
            ctx.triple,
            ctx.swift_cache_root,
            &mut args,
            separate.then_some(&mut link),
        )
    };
    if clipboard {
        attach(clipboard::Adapter::Clipboard)?;
    }
    if ctx.own.background_tasks {
        sources.push(root().join("apple/background/BackgroundHost.swift"));
        sources.swift(
            ctx.own.packages.background_calls,
            "background/BackgroundModules",
        );
        sources.swift(
            ctx.own.module_tasks || ctx.own.activity_presses,
            "background/BackgroundWake",
        );
        sources.swift(ctx.own.module_tasks, "background/ModuleTasks");
        sources.swift(ctx.own.activity_presses, "background/PressHost");
        attach(clipboard::Adapter::Background {
            has_exact_modules: clipboard,
        })?;
    }
    let package_build = native_views::local::Build {
        out: ctx.out,
        cache: ctx.swift_cache_root,
        resources: ctx.bundle,
        sdk: ctx.sdk,
        sdk_name: ctx.sdk_name,
        triple: ctx.triple,
        has_exact_modules: ctx.own.config.clipboard_writer || ctx.own.background_tasks,
    };
    if separate {
        link.extend(packages.attach_development(&package_build, &mut sources)?);
    } else {
        args.extend(packages.attach(&package_build, &mut sources)?);
    }
    if let Some(jobs) = ctx.jobs {
        if sources.contains(&jobs.transport.join("libExactTransport.a")) {
            args.extend(["-I".into(), jobs.transport.display().to_string()]);
        }
    }
    let renderer = ctx.uniform.as_ref();
    let renderer = renderer.map(|_| root().join("uniform/apple/include"));
    let directories = [ctx.out.to_path_buf(), root().join("apple/include")];
    for directory in directories.into_iter().chain(renderer) {
        args.extend(["-I".into(), directory.display().to_string()]);
    }
    let ordinary_resident = ctx.resident.filter(|recipe| !recipe.kind.draws());
    if let Some(recipe) = ordinary_resident {
        args.extend(recipe.ordinary_swift_flags());
    }
    if let Some(canvas) = ctx.canvas_product {
        args.extend(canvas.configuration.swift_input_flags());
        if simulator && canvas.fixture {
            sources.push(root().join("apple/tool/tests/canvas/ResidentPixels.swift"));
        }
        args.extend(swift_defines([
            (simulator && canvas.fixture, "CANVAS_ACCEPTANCE"),
            (true, "CANVAS"),
            (development, "CANVAS_DEVELOPMENT"),
        ]));
    }
    // Scope feature macros to the bridge so the host and its libraries
    // can import the same Clang SDK modules.
    let per_app = ordinary_resident.is_none();
    if per_app {
        for (enabled, flag) in bridge_flags(
            hooks,
            ctx.own.config.geometry_observers,
            ctx.flags.scene_admission,
        ) {
            if enabled && incremental {
                bridge.insert_str(0, &format!("#define {} 1\n", &flag[1][2..]));
            } else if enabled {
                args.extend(strings(flag));
            }
        }
    }
    fs::write(ctx.out.join("Bridge.h"), bridge)?;
    if hooks.vectors || hooks.sdui {
        let archive = vectors::swift(
            ctx.out,
            ctx.sdk,
            ctx.triple,
            development,
            [
                ctx.shared_host || ctx.own.config.uikit.vector_clips,
                ctx.shared_host || ctx.own.config.uikit.vector_gradients,
                ctx.shared_host || hooks.vector_motion,
                ctx.shared_host || hooks.vector_loops,
            ],
            &hooks.vector_colours,
            ctx.swift_cache_root,
            separate.then_some(&mut args),
        )?;
        if !ctx.compile_only {
            let linker = if separate { &mut link } else { &mut args };
            linker.push(archive.display().to_string());
        }
        args.extend(["-I".into(), ctx.out.display().to_string()]);
    }
    if ctx.own.config.update_refusals && ctx.delivery_json.is_some() {
        args.extend(strings(&["-D", "EXACT_UPDATE_REFUSALS"]));
    }
    if ctx.flags.field_change && per_app {
        args.extend(strings(&["-D", "FIELD_CHANGE"]));
    }
    // App Intents uses reflection to match a parameter to its stored field.
    let app_swift = has_app_swift(packages, false) || ctx.own.has_intent_parameters();
    let mut exported_hooks = Vec::new();
    if !development {
        args.extend(macos_release_swift_flags(app_swift));
        if !ctx.compile_only {
            let linker = if separate { &mut link } else { &mut args };
            let (flags, hooks) =
                ios_release_link_flags(packages, ctx.out, !ctx.app_worlds.is_empty())?;
            linker.extend(flags);
            exported_hooks = hooks;
        }
    }
    if let Some(recipe) = ctx.resident.filter(|recipe| recipe.kind.draws()) {
        args.extend(
            ctx.canvas_product
                .expect("resident Canvas product")
                .configuration
                .resident_swift_defines(recipe.kind),
        );
    } else if per_app {
        let transport = sources.iter().any(|p| p.ends_with("TransportHost.swift"));
        let counted = ctx.probe.is_some_and(|p| p.name == "counted");
        args.extend(swift_defines(host_defines(&hooks, &ctx.flags)));
        args.extend(swift_defines([
            (ctx.piece == "image_reports", "IMAGE_REPORTS"),
            (transport, "TRANSPORT"),
            // This flag links didMoveToWindow even without navigation or a canvas.
            (document_head(hooks, ctx.own), "DOCUMENT_HEAD"),
            (counted, "ORIGIN_ROW_REUSE"),
            (ctx.app == "notes", "NOTES"),
            (reference, "REFERENCE"),
            (development, "DEVELOPMENT"),
        ]));
    }
    let captured = ctx
        .selected_inputs
        .filter(|_| per_app && ctx.origin.is_none());
    args.extend(swift_defines([(
        per_app && hooks.has_acceptance(),
        "ACCEPTANCE",
    )]));
    args.extend(swift_defines(captured_defines(captured)));
    sources.swift(ctx.observed || hooks.notes_acceptance, "swift/Observation");
    if ctx.own.simulator_checks(ctx.options) {
        if hooks.nested_paging_fixture {
            sources.group("tool/tests/nested_paging", &["Witness", "PlacementWitness"]);
        }
        let geometry =
            ctx.app == "scene-admission" || (ctx.canvas_product.is_some() && development);
        sources.swift(geometry, "tool/tests/scene_admission/ScrollGeometry");
        sources.swift(
            hooks.scene_admission_acceptance,
            "tool/tests/scene_admission/Read",
        );
        sources.swift(
            hooks.dialog_access_fixture,
            "tool/tests/dialog_access/Witness",
        );
        if hooks.window_host && ctx.resident.is_none() {
            sources.group(
                "tool/tests/navigation",
                &["Walk", "WalkDrive", "WalkFieldReturn"],
            );
            sources.sdk_swift(true, "tool/tests/navigation/WalkBars", ctx.sdk)?;
        }
        if hooks.native_callback_acceptance {
            sources.push(root().join("apple/tool/tests/navigation/NativeCallbacks.swift"));
        }
        args.extend(swift_defines([
            (hooks.nav_pop_acceptance, "NAV_POP_ACCEPTANCE"),
            (
                hooks.native_callback_acceptance,
                "NATIVE_CALLBACK_ACCEPTANCE",
            ),
        ]));
    }
    if ctx.observed {
        sources.swift(!reference, "swift/AppliedTree");
        args.extend(strings(SWIFT_OBSERVATION));
    }
    ctx.own.mark(&mut sources);
    if ctx.observed || hooks.notes_acceptance || ctx.launch_marks {
        let clock =
            prebuilt::compile_clock_object(ctx.sdk_name, ctx.triple, ctx.sdk, ctx.out, separate)?;
        if !ctx.compile_only {
            let inputs = if separate { &mut link } else { &mut args };
            inputs.push(clock.display().to_string());
        }
    }
    widgets::link(ctx, &mut sources, &mut args)?;
    prebuilt::status_observation(simulator, ctx.app, ctx.app_dir, &mut sources, &mut args);
    seed_patches::stage_development_sources(development, &mut sources, ctx.out)?;
    let start = args.len();
    if separate {
        let (swift, libraries): (Vec<_>, Vec<_>) = sources
            .into_iter()
            .partition(|p| p.extension().is_some_and(|ext| ext == "swift"));
        let object = native_views::reuse::host_object(ctx.out, &args, &swift)?;
        link.push(object.display().to_string());
        link.extend(libraries.iter().map(|p| p.display().to_string()));
        args = link;
    } else {
        args.extend(
            sources
                .iter()
                .filter(|path| {
                    !ctx.compile_only || path.extension().is_none_or(|extension| extension != "a")
                })
                .map(|path| path.display().to_string()),
        );
    }
    if ctx.compile_only && !reference {
        captured_inputs::check_clock(hooks.clock, ctx.selected_inputs, ctx.piece, &args)?;
    }
    if ctx.compile_only {
        args.extend(strings(&["-emit-object", "-o"]));
        args.push(ctx.out.join("ExactHello.o").display().to_string());
        run_swift(&args, ctx.swift_cache_root)?;
        return Ok(None);
    }
    let jobs = incremental.then_some(start..args.len());
    link_and_finalize(
        ctx,
        &package_build,
        &names,
        args,
        action,
        jobs,
        &exported_hooks,
    )
}

pub(super) fn embedded_release_flags() -> &'static [&'static str] {
    &[
        "-Xfrontend",
        "-disable-reflection-metadata",
        "-Xfrontend",
        "-mergeable-traps",
    ]
}

pub(super) fn sites_symbol(
    origin: Option<&origin::Origin>,
    inputs: Option<CapturedInputs>,
    worker: bool,
) -> String {
    let prefix = haptics::action_prefix(origin, inputs, worker);
    format!("{prefix}development_sites")
}

#[cfg(test)]
#[path = "progressive_blur_tests.rs"]
mod progressive_blur_tests;

#[cfg(test)]
#[path = "swift_link_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "release_flags_tests.rs"]
mod release_flags_tests;

impl CapturedInputs {
    pub fn prefix(self) -> &'static str {
        Self::publisher(false)
    }

    pub fn publisher(companion: bool) -> &'static str {
        swift(companion, "exact_images_clock_shown_", "exact_clock_shown_")
    }
}
