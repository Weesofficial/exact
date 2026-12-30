//! Plan-level capability selection for macOS Core products (`LLP 1252`, `LLP 1258.001`, `P9`).

use crate::MacosAppConfig;
use exact_apple_tool::selection::appkit::{
    node_has, plan_uses_form_controls, plan_uses_menu_placement, plan_uses_window_links,
    uses_shared_editor, worker_font_weights,
};
use exact_apple_tool::selection::sized_control;
use exact_apple_tool::{
    build::{native_views::local, scene_catalogue, CapturedInputs, CoreArchivePlan},
    selection,
};
use exact_core_plan::{presentation, AdmissionHost, BindingKey};
use exact_plan::{EventKind, Plan};
use exact_scene::Role;
use exact_schema::PropId::{
    AccessibilityChecked, AccessibilityExpanded, AccessibilityPressed, AccessibilitySelected,
};
use exact_schema::{NodeType, PropId, StyleId};

mod menus;
use menus::{menu_groups, menu_popovers, paragraph_menus, role_inside, toolbar_groups};

pub(crate) fn mac_access_sets(plan: &Plan) -> bool {
    selection::has_role(plan, &["tree", "treeitem"])
        || selection::native_property(
            plan,
            &[
                PropId::AccessibilityRowCount,
                PropId::AccessibilityColCount,
                PropId::AccessibilityRowIndex,
            ],
        )
}

#[derive(Default)]
struct Requirements {
    hint: bool,
    input: bool,
    shown: bool,
    standard_library: bool,
}

// The flags used to generate Swift links and the template's capability set
// come from one declaration. Destructure Core exhaustively so new archive
// inputs require a compatibility decision. Swift rows give the template default,
// the host requirements and the emitted name. Derived predicates read
// only the direct selections, regardless of the order of the rows.
macro_rules! selection_flags {
    (
        core {
            $($core:ident: $linked:literal $([$($core_need:ident),+])?
                $(derived($archive:expr))? $(from $core_test:expr)?,)*
        }
        swift($plan:ident, $config:ident, $release:ident, $views:ident, $modules:ident)
        deriving_from $base:ident {
            $($flag:ident: $enabled:literal $([$($need:ident),+])? $(=> $name:literal)?
                $(derived($derived:expr))? $(from $predicate:expr)?,)*
        }
    ) => {
        /// Resolved single-archive build selection for a macOS Core product (`P11`).
        #[derive(Clone, Debug, Default)]
        pub struct SelectedPlan {
            pub archive_plan: CoreArchivePlan,
            release_links: Option<Result<String, crate::MacosAdmissionRefusal>>,
            pub(crate) account: Option<exact_apple_tool::build::account_origin::Account>,
            pub(crate) workspace_columns: Vec<String>,
            pub(crate) workspace_save: Option<String>,
            pub(crate) sound_files: Vec<String>,
            pub worker_font_weights: Vec<u32>,
            pub image_events: exact_apple_tool::build::ImageEvents,
            pub(crate) split_preferences: Vec<(u32, String, bool)>,
            pub route_dividers: Vec<(u32, u32, u32, u32)>,
            pub route_heights: Vec<(u32, String)>,
            pub form_widths: Vec<(u32, f64)>,
            pub illustrations: Vec<(usize, String, String)>,
            pub reader_loads: Vec<usize>,
            pub reader_navigations: Vec<usize>,
            pub reader_taps: Vec<usize>,
            pub reader_losses: Vec<usize>,
            pub reader_messages: Vec<usize>,
            pub reader_closes: Vec<usize>,
            pub reader_scrolls: Vec<usize>,
            pub launch: Vec<String>,
            pub tooltip_delays: [Option<u16>; 2],
            pub(crate) default_world: String,
            pub(crate) world_selector: String,
            pub(crate) embedded_session: bool,
            pub captured: Option<CapturedInputs>,
            $(pub $flag: bool,)*
            pub no_std: bool,
        }

        /// Full-capability selection for the cached dynamic-core `ExactDevHost.app` template.
        pub fn dynamic_dev_selection(minimum_os: &str) -> SelectedPlan {
            SelectedPlan {
                $($flag: $enabled,)*
                archive_plan: CoreArchivePlan {
                    $($core: $linked,)*
                    target: macos_target_triple().to_owned(),
                    deployment_target: Some(minimum_os.to_owned()),
                    catalogue: "rust-vectors-admission-images".to_owned(),
                    piece: "inputs".to_owned(),
                    quick: true,
                    ..Default::default()
                },
                image_events: exact_apple_tool::build::ImageEvents {
                    load: true,
                    error: true,
                },
                captured: Some(CapturedInputs {
                    clock: true,
                    shown: true,
                }),
                ..Default::default()
            }
        }

        impl SelectedPlan {
            /// Add all the shared development host has. An app that needs more than that
            /// host then keeps the host it builds when an edit uses another feature. A store
            /// compiles for its plan.
            pub(crate) fn widen(&mut self, config: &MacosAppConfig) -> bool {
                if config.store {
                    return false;
                }
                let host = dynamic_dev_selection(&config.minimum_os);
                $(self.$flag |= host.$flag;)*
                $(self.archive_plan.$core |= host.archive_plan.$core;)*
                self.archive_plan.catalogue = host.archive_plan.catalogue;
                self.archive_plan.piece = host.archive_plan.piece;
                self.image_events = host.image_events;
                self.captured = host.captured;
                self.label_selection |= self.tier2;
                self.no_std = false;
                true
            }

            fn from_plan(
                $plan: &Plan, $config: &MacosAppConfig, $release: bool, $views: bool, $modules: bool,
            ) -> Self {
                use EventKind::*;
                let default_world = default_world($plan, $config);
                let $base = Self {
                    archive_plan: CoreArchivePlan {
                        $($($core: $core_test,)?)*
                        ..Default::default()
                    },
                    $($($flag: $predicate,)?)*
                    illustrations: exact_apple_tool::build::reader::illustrations($plan),
                    reader_loads: crate::reader::listeners($plan, Load),
                    reader_navigations: crate::reader::listeners($plan, Navigate),
                    reader_taps: exact_apple_tool::build::reader::tapped_links($plan),
                    reader_losses: crate::reader::listeners($plan, Navigateerror),
                    reader_messages: crate::reader::listeners($plan, Message),
                    reader_closes: crate::reader::listeners($plan, Close),
                    reader_scrolls: crate::reader::listeners($plan, Scroll),
                    sound_files: exact_apple_tool::build::sounds::files($plan),
                    worker_font_weights: worker_font_weights($plan),
                    launch: $config.launch.clone(),
                    tooltip_delays: $config.tooltip_delays,
                    world_selector: exact_apple_tool::build::world_surface_selector($plan, default_world),
                    default_world: default_world.to_owned(),
                    ..Self::default()
                };
                Self {
                    $($($flag: $derived,)?)*
                    archive_plan: CoreArchivePlan {
                        $($($core: $archive,)?)*
                        ..$base.archive_plan
                    },
                    ..$base
                }
            }

            fn requirements(&self) -> Requirements {
                let mut needs = Requirements::default();
                $($($(needs.$core_need |= self.archive_plan.$core;)+)?)*
                $($($(needs.$need |= self.$flag;)+)?)*
                needs
            }

            pub(crate) fn emit_swift_flags(&self, swift: &mut String) {
                use std::fmt::Write;
                $(
                    $(writeln!(swift, "let {}: Bool = {}", $name, self.$flag).unwrap();)?
                )*
            }

            pub(crate) fn capabilities(&self) -> std::collections::BTreeSet<&'static str> {
                let CoreArchivePlan {
                    target: _, deployment_target: _, catalogue: _, piece: _, playback: _,
                    // A Mac app's text has one size, so no limit is reached.
                    text_size_limit: _,
                    // The shared text session is a build choice. Development hosts
                    // and releases with signed updates keep the general readers.
                    text_root: _, uikit: _, quick: _,
                    // `mac_reader` selects the reader of this host.
                    reader: _,
                    queries, mac_store, mac_store_package, mac_store_sources, data_actor, event_streams, $($core,)*
                } = &self.archive_plan;
                let mut flags = std::collections::BTreeSet::new();
                let mut add = |name, enabled: bool| flags.extend(enabled.then_some(name));
                $(add(stringify!($flag), self.$flag);)*
                $(add(concat!("core.", stringify!($core)), *$core);)*
                add("data_actor", !data_actor.is_empty());
                add("event_streams", !event_streams.is_empty());
                add("socket_streams", exact_apple_tool::build::streams::sockets(event_streams));
                let media = self.archive_plan.playback;
                add("audio_level", media.audio_level);
                add("audio_reports", media.audio_reports);
                add("audio_ticks", media.audio_ticks);
                add("audio_part", media.audio_part);
                add("audio_buffering", media.audio_buffering);
                add("video_ticks", self.archive_plan.playback.video_ticks);
                add("image_load", self.image_events.load);
                add("image_error", self.image_events.error);
                add("captured_clock", self.captured.is_some_and(|c| c.clock));
                add("captured_shown", self.captured.is_some_and(|c| c.shown));
                add("queries", queries.is_some());
                add("store", mac_store.is_some() || mac_store_package.is_some() || !mac_store_sources.is_empty());
                add("launch", !self.launch.is_empty());
                add("tooltip_delays", self.archive_plan.interest && self.tooltip_delays != [None; 2]);
                add("route_dividers", !self.route_dividers.is_empty());
                add("route_heights", !self.route_heights.is_empty() || !self.form_widths.is_empty());
                add("reader", !self.reader_loads.is_empty() || !self.reader_navigations.is_empty()
                    || !self.reader_losses.is_empty() || !self.reader_messages.is_empty() || !self.reader_closes.is_empty()
                    || !self.reader_scrolls.is_empty());
                flags
            }
        }
    };
}

selection_flags! {
    core {
        development: true from !release,
        images: true derived(base.vectors || base.video_poster || selection::native(plan, "Image")
            || base.archive_plan.inline_atoms),
        worlds: false,
        canvas_capture: false [input, shown, standard_library] from exact_core_plan::uses_canvas_capture(plan),
        tier2: false derived(base.tier2),
        uniform: false from config.uniform,
        gestures: false,
        tier2_stress_lab: false,
        literal_colours: true from true,
        debug_info: false from release,
        appkit_host: true from true,
        mac_margins: true from selection::appkit::container_margins(plan),
        mac_reader: false,
        reader_fetch: false [shown] derived(!base.illustrations.is_empty()),
        reader_links: false [shown] derived(!base.reader_navigations.is_empty()),
        reader_edges: false from exact_core_link::reader::covered(plan),
        reader_lost: false [shown] derived(!base.reader_losses.is_empty()),
        reader_selection: false [shown] from exact_core_link::reader::selection(plan),
        reader_place: false [shown] derived(!base.reader_scrolls.is_empty()
            || crate::reader::opens_at_a_place(plan)),
        mac_sidebar_sections: true derived(base.tab_sidebar && exact_core_link::plan_uses_sidebar_sections(plan)),
        mac_sidebar_content: true derived(base.tab_sidebar && exact_core_link::plan_uses_sidebar_content(plan)),
        mac_table: false,
        mac_save: false,
        mac_meter: true from plan.nodes.iter().any(|node|
            node.node_type == NodeType::View as u8 && can_have_role(plan, &node, "meter")),
        mac_access_sets: false [hint] from mac_access_sets(plan),
        list_selection: false [input] from exact_core_plan::lists::uses_selection(plan),
        list_strip: false [input] from exact_core_plan::lists::uses_strip(plan),
        list_pins: false [input] from exact_core_plan::lists::uses_pins(plan),
        mac_type_select: false [hint] from selection::native_property(plan, &[PropId::TypeSelect]),
        mac_first_click: true [hint] from exact_core_plan::accepts_first_click(plan),
        mac_key_groups: true [hint] from selection::key_groups(plan),
        mac_swipes: false derived(base.swipes),
        font_smoothing: true [shown] from has_style(plan, StyleId::FontSmoothing),
        selection_events: true,
        scroll_drags: true [input] from exact_core_plan::scroll_drags(plan),
        snap_changes: true [input] from exact_core_plan::snap_changes(plan),
        load_sizes: true [input] from exact_core_plan::load_sizes(plan),
        mac_paragraph_menus: true,
        composition: true [shown] from handles(plan, &[Compositionstart, Compositionend]),
        mac_file_drops: true [shown] derived(base.file_drops),
        link_drags: true from selection::link_moves(plan),
        drag_results: true from selection::drag_results(plan),
        paste: true [shown] derived(handles(plan, &[Paste])),
        paste_items: true [shown] derived(handles(plan, &[Paste]) && exact_core_plan::paste_items_required(plan)),
        paste_html: true [shown] derived(handles(plan, &[Paste])
            && exact_core_plan::paste_html_required(plan)),
        writing_suggestions: true [hint] from selection::writing_suggestions(plan),
        vertical_input: true [hint] from exact_core_link::plan_uses_vertical_input(plan),
        field_length: true from selection::field_length(plan),
        field_graphemes: true from selection::field_graphemes(plan),
        editor_find: true from exact_core_plan::native_tables::editor_find(plan),
        range_frames: true from exact_core_plan::uses_range_frame(plan),
        page_scroll: true from exact_core_link::plan_uses_page_scroll(plan),
        scroll_metrics: true from exact_core_plan::uses_scroll_metrics(plan),
        swipe_toggles: true [input] from presentation::has_swipe_toggles(plan),
        text_line_ink: true from exact_core_plan::decoration_ink(plan),
        text_language: true from exact_core_plan::text_language(plan),
        shared_labels: true from selection::shared_labels(plan),
        scroll_clip: true from exact_core_plan::scroll_clip_margin(plan),
        hover_look: true from exact_core_plan::hover_looks(plan),
        focus_look: true [hint] from plan.looks.iter().any(|look| {
            look.held() == 2 && look.up() == 0 && look.bindings.iter().any(|id| {
                matches!(plan.binding(id).style_id(),
                    Some(StyleId::BackgroundColor | StyleId::Opacity | StyleId::Scale))
            })
        }),
        scroll_zoom: true from exact_core_plan::max_zoom(plan),
        image_fade: true from exact_core_plan::image_fade(plan),
        box_edges: true from selection::box_edges(plan),
        apple_backdrop: true from exact_core_plan::backdrops::has_backdrops(plan),
        popover_side: true from selection::mac_popover_side(plan),
        text_popover: true from selection::text_popover(plan),
        modal_panels: true from selection::modal_panels(plan),
        popover_anchor: true from selection::mac_popover_anchor(plan),
        popover_rect: true from selection::popover_rect(plan),
        box_transforms: true from exact_core_link::plan_uses_box_lists(plan),
        list_transitions: true derived(base.archive_plan.box_transforms && base.list_transitions),
        background_layers: true from exact_core_link::plan_uses_background_layers(plan),
        mac_split_resize: false,
        pane_choice: true from plan.pane_slots().next().is_some(),
        mac_replacements: false,
        mac_focus: true derived(base.focus_events),
        focus_pairs: true derived(base.focus_pairs),
        mac_characters: true derived(base.character_ranges),
        event_facts: true derived(base.event_facts),
        mac_show_file: false [shown] from exact_core_plan::show_file_required(plan),
        mac_text_export: false [shown] from exact_core_plan::text_export_required(plan),
        document_commands: false from exact_core_link::reader::selected(plan)
            && exact_core_plan::document_commands_required(plan),
        mac_export_check: false derived(base.archive_plan.mac_text_export
            || exact_core_plan::declares_text_export(plan)),
        markdown_runs: true [standard_library] from selection::markdown_labels(plan),
        geometry_observers: true [input] from handles(plan, &[Resize, Intersect, Truncationchange]),
        host_requires_std: true,
        paint_order: true,
        ibex_carrier: true from exact_core_plan::has_app_sources(plan)
            && !crate::calls::store_owns_all(plan, config),
        app_code: true from config.app_code && exact_core_plan::has_app_sources(plan),
        app_direct: true,
        app_http: true,
        app_upload: true,
        app_download: true,
        app_socket: false,
        app_secrets: false,
        app_modules: false from app_modules,
        module_emissions: false from exact_core_plan::host_facts::foreground_events(plan),
        mac_view_commands: false,
        lossless_changes: true from exact_core_plan::lossless_changes(plan),
        shared_streams: true from exact_core_plan::shares_streams(plan),
        app_module_views: false from local_views,
        account_windows: false,
        wakelock: false from exact_core_plan::wakelock_required(plan),
        sounds: true from exact_core_plan::sounds_required(plan),
        worker_haptics: false,
        field_decorations: false [hint] from exact_core_plan::field_decorations(plan),
        inline_atoms: false from exact_core_plan::atom_faces(plan),
        atom_press: false [shown] from exact_core_plan::atom_press(plan),
        copy_image: true from exact_core_plan::copy_image_required(plan),
        clipboard_writer: true from exact_core_plan::clipboard_writer_required(plan),
        clipboard_html: true from local::needs_clipboard_sanitizer(plan),
        header_default: true [hint] from selection::header_default(plan),
        bar_priority: true [hint] from exact_core_plan::visibility_priority(plan),
        bar_axis: false,
        bar_groups: true [hint] from toolbar_groups(plan),
        bar_placement: true [hint] from plan.bindings.iter().any(|b|
            b.is_prop(PropId::ToolbarPlacement) && b.direct_text(plan) == Some("window")),
        back_display: false,
        title_segments: true from selection::headers::controls(plan).segments,
        destructive_button: true from exact_core_link::plan_uses_destructive_button(plan),
        button_hints: true [hint] from selection::native_property(plan, &[PropId::AccessibilityHint, PropId::AccessibilityInputLabels, PropId::AccessibilityValue]),
        access_options: true from exact_core_plan::access_options(plan),
        accessibility_actions: true from exact_core_plan::accessibility_actions(plan),
        invokers: true,
        pinch: true [input] from exact_core_plan::pinches(plan),
        layout_pan: true from presentation::conditional_pan(plan),
        interest: true [input] from selection::native_property(plan, &[PropId::Interestfor]),
        show_picker: true from exact_core_plan::uses_show_picker(plan),
        file_picker: true from selection::native(plan, "File"),
        file_folders: true from exact_core_plan::folder_input(plan),
        file_photos: true from exact_core_plan::photo_inputs(plan),
        file_cancel: true [hint] from exact_core_plan::file_inputs(plan)
            .any(|id| exact_core_plan::handles(plan, &plan.node(id), Cancel)),
        file_error: true [hint] from exact_core_plan::file_inputs(plan)
            .any(|id| exact_core_plan::handles(plan, &plan.node(id), Error)),
        slider_text: true derived(base.own_spinbutton || base.range_text),
        window_rotors: true [hint] from exact_core_plan::window_rotors(plan),
        list_rotors: true [hint] from exact_core_plan::list_rotors(plan),
        slider_limits: true from exact_core_plan::slider_limits(plan),
        suggestions: true derived(base.slider_marks || base.field_suggestions),
        slider_neutral: true from exact_core_plan::slider_neutral(plan),
        select_push: false,
        bound_path: true derived(base.vectors && (0..plan.nodes.len() as u32)
            .any(|i| exact_vector::lower::has_bound_path(plan, i))),
        sizing_titles: true from exact_core_plan::sizing_titles(plan),
        button_subtitles: true from exact_core_plan::button_subtitles(plan),
        date_picker: true derived(base.day_picker || base.time_picker || base.date_time_picker),
        color_well: true from exact_core_plan::needs_color_well(plan),
        control_label: true [shown] from selection::control_label(plan),
        select_control: true from exact_core_link::plan_uses_select(plan),
        search_tokens: true from exact_core_plan::search_tokens(plan),
        live_options: true from exact_core_plan::select_mounts(plan).next().is_some(),
        switch_control: true from exact_core_plan::needs_switch(plan),
        system_spacing: true from exact_core_plan::needs_system_spacing(plan),
        localized: false from selection::reads_region(plan),
        glass_availability: true from selection::glass_availability(plan),
        screen_turn: true from plan.resources.iter().any(|row| exact_core_plan::reads_orientation(plan, &row)),
        wall_clock: true from plan.locale.is_some() || selection::reads_wall_clock(plan),
        frame_counts: true from exact_core_plan::host_facts::reads_frames(plan),
        update_refusals: true from exact_core_plan::host_facts::reads_delivery_refusal(plan),
        bundle_version: true from exact_core_plan::host_facts::reads_bundle_version(plan),
        restart_session: true [input, standard_library] from exact_core_link::plan_restarts_session(plan),
        motion_results: true [input, standard_library] from exact_core_plan::uses_motion_results(plan),
        motion_transaction: true [standard_library] from exact_core_plan::uses_motion_transaction(plan),
        reveal_results: true [input] from !plan.result_actions().is_empty(),
        text_ranges: true [input] from plan.uses_text_ranges(),
        url_results: true [input] derived(base.url_queries || base.url_replies),
        share_results: true [input] from exact_core_plan::share_results_required(plan),
        share_files: true [standard_library] from selection::share_files_required(plan, "macos"),
        share_html: true from selection::share_html_required(plan),
        share_preview: true from exact_core_plan::share_preview_required(plan),
        forget: true from exact_core_plan::calls_command(plan, exact_plan::FORGET),
        root_settings: true from plan.root_settings_required(),
        restoration_state: true from plan.has_restoration_state(),
        // The scene's entry is for iOS; this host publishes its window itself.
        shared_settings: true derived(base.multi_window && base.archive_plan.root_settings),
        timer_delays: true from selection::timer_delays(plan, config.any_expression),
        any_expression: false from config.any_expression,
    }
    swift(plan, config, release, local_views, app_modules) deriving_from base {
        worker_engine: false,
        typography: true => "macosHasTypography" from selection::typography(plan)
            || has_style(plan, StyleId::WritingMode)
            || exact_core_link::plan_uses_font_typography(plan),
        middle_ellipsis: true => "macosHasMiddleEllipsis" from selection::middle_ellipsis(plan),
        line_room: true from selection::line_room(plan),
        numerals: true from selection::numerals(plan),
        vertical_text: true from has_style(plan, StyleId::WritingMode),
        text_box: true from has_style(plan, StyleId::TextBoxTrim),
        text_labels: true from node_has(plan, NodeType::Text, PropId::AccessibilityLabel),
        custom_fonts: true [standard_library] from exact_core_link::plan_uses_custom_fonts(plan),
        font_families: true derived(base.custom_fonts || base.archive_plan.markdown_runs
            || has_style(plan, StyleId::FontFamily)),
        popover_movement: true derived(base.archive_plan.popover_side
            || selection::native_property(plan, &[PropId::Popover])),
        native_hints: true,
        native_events: true,
        scene_admission: true [hint] => "macosHasSceneAdmission" from selection::native(plan, "Head")
            || selection::landmarks(plan)
            || selection::colour_scopes(plan)
            || has_style(plan, StyleId::FontSmoothing)
            || exact_core_link::plan_uses_set_scheme(plan),
        caret_color: true derived(base.field && has_style(plan, StyleId::CaretColor)),
        appearance: true from selection::appearance(plan),
        visual_effects: true [hint] => "macosHasVisualEffects" from selection::visual_effects(plan),
        swipe_actions: true [hint] from presentation::has_swipe_groups(plan),
        snap: true [hint] => "macosHasSnap" from selection::snap(plan),
        scroller_style: true [hint] from exact_core_plan::scroller_style(plan),
        scroll_indicators: true => "macosHasScrollIndicators" from selection::scroll_indicators(plan),
        scroll_policy: true [hint] from selection::native_property(plan, &exact_schema::safe_area::SCROLL_PROPERTIES),
        refresh: true [input] from exact_core_link::plan_uses_refresh(plan),
        selection_results: true from !plan.selection_actions().is_empty(),
        reveal_following: true from !plan.reveal_actions().is_empty(),
        scroll_positions: true from selection::native_property(plan, &[PropId::ScrollLeft, PropId::ScrollTop])
            || exact_core_plan::lists::has_scroll_from_end(plan),
        scroll_geometry: true [hint] from selection::geometry_scroll(plan),
        // A reveal that names an action is answered even where nothing scrolls.
        scroll: true => "macosHasScroll" from selection::native(plan, "Scroll")
            || !plan.reveal_actions().is_empty(),
        strip_placement: false => "macosHasListStrip" derived(base.archive_plan.list_strip),
        overscroll: true [hint] derived(base.scroll && has_style(plan, StyleId::OverscrollBehaviorY)),
        virtual_lists: true derived(base.scroll && exact_core_plan::lists::uses_window(plan)),
        pinned_headers: true derived(base.scroll && selection::pinned_headers(plan)),
        grouped_rows: true [hint] from presentation::has_grouped_rows(plan),
        sidebar_list: false [hint] from exact_apple_stamp::classify::unlinked_sidebar(plan).is_some(),
        workspace_counts: true,
        viewport: true [hint],
        screen_reader: true from selection::reads_resource(plan, "exactViewport", &["screenReader"]),
        fullscreen: true from selection::reads_resource(plan, "exactViewport", &["displayMode", "fullscreen"]),
        color_scheme: true from selection::reads_resource(plan, "exactViewport", &["prefersColorScheme"]),
        reduced_motion: true from selection::reads_resource(plan, "exactViewport", &["prefersReducedMotion"]),
        reduced_transparency: true from selection::reads_resource(plan, "exactViewport", &["prefersReducedTransparency"]),
        contrast: true from selection::reads_resource(plan, "exactViewport", &["prefersContrast"]),
        color_differentiation: true from selection::reads_resource(plan, "exactViewport", &["differentiateWithoutColor"]),
        show_borders: true from selection::reads_resource(plan, "exactViewport", &["showBorders"]),
        system_scheme: true derived(base.archive_plan.glass_availability || base.archive_plan.screen_turn || base.screen_reader || base.fullscreen || base.color_scheme
            || base.reduced_motion || base.reduced_transparency || base.contrast
            || base.color_differentiation || base.show_borders || !config.window.traffic_lights),
        default_focus: true from exact_core_plan::default_focus(plan),
        access_actions: true from exact_core_plan::access_actions(plan),
        access_details: true from exact_core_plan::access_details(plan),
        spoken_ranges: true from selection::spoken_ranges(plan),
        stepper: true from exact_core_plan::needs_stepper(plan),
        slider_marks: true from exact_core_plan::suggests(plan, exact_core_plan::SuggestionKind::Range),
        field_suggestions: true from exact_core_plan::suggests(plan, exact_core_plan::SuggestionKind::Text),
        range_text: true from exact_core_plan::needs_slider_text(plan),
        own_spinbutton: true from exact_core_plan::own_spinbutton(plan),
        live_regions: true from selection::native_property(plan, &[PropId::AccessibilityLive])
            || selection::has_role(plan, &["alert", "status"]),
        window_corners: true from selection::window_corners(plan),
        window_content_insets: true,
        screen_insets: true,
        native_chain: true from selection::native_chain(plan),
        auxiliary_areas: true from exact_core_plan::geometry_auxiliary(plan),
        opening_cover: false,
        window_page: true from plan.has_live_sources() || exact_core_plan::host_facts::foreground_events(plan) || plan.resources.iter()
            .any(|row| exact_core_plan::host_facts::reads_window(plan, row, None)),
        window_name: true from selection::reads_resource(plan, exact_plan::page::SOURCE, &["name"]),
        keep_running: true from config.window.keep_running,
        hidden_title: true => "macosHasHiddenTitle" from config.window.hidden_title,
        hide_buttons: true => "macosCanHideButtons" from !config.window.traffic_lights,
        window_background: true => "macosHasWindowBackground" from config.window.background.is_some(),
        accessory: true from config.accessory,
        automatic_activation: true from config.automatic_activation,
        image_data: true,
        source_pictures: true from plan.has_pictures(),
        live_reads: true from plan.has_live_sources(),
        image_cache_only: true from contract::cache_only_image(plan).is_some(),
        image_edges: true from selection::image_edges(plan),
        symbol_paint: true from has_style(plan, StyleId::SymbolRendering),
        symbol_value: true from selection::symbol_value(plan),
        symbol_scale: true from selection::symbol_scale(plan),
        symbol_replace: true from selection::symbol_replace(plan),
        face_options: true from selection::face_options(plan),
        symbol_variants: true from selection::symbol_variants(plan),
        item_order: true from has_style(plan, StyleId::Order),
        field: true from selection::native(plan, "Field"),
        // The engine's submit site is part of the native input layer.
        field_submit: true [hint] derived(base.field && selection::field_submit(plan)),
        recipient_fields: true from node_has(plan, NodeType::TextInput, PropId::Multiple),
        password_field: true from selection::password_field(plan),
        bare_field: true from selection::bare_field(plan),
        spaced_field: true from selection::spaced_field(plan),
        markdown_editor: true [hint, standard_library] from selection::markdown_editor(plan),
        markdown_format: true derived(base.markdown_editor && selection::markdown_format(plan)),
        block_moves: true derived(base.markdown_editor && selection::block_moves(plan)),
        field_atoms: false [hint, standard_library] from exact_core_plan::field_atoms(plan),
        block_handles: true derived(base.markdown_editor && selection::block_handles(plan)),
        textarea: true from selection::textarea(plan),
        editor_padding: true [hint] derived(base.textarea && selection::inset_readers::inset_readers(plan).scroll_credit),
        growing_textarea: true [hint] from selection::growing_textarea(plan),
        option_groups: true => "macosHasOptionGroups"
            from exact_core_plan::option_groups(plan).next().is_some(),
        option_lines: true => "macosHasOptionLines"
            from exact_core_plan::option_lines(plan).next().is_some(),
        form_controls: true [shown] derived(base.archive_plan.control_label || plan_uses_form_controls(plan)),
        day_picker: true from selection::native(plan, "Date"),
        time_picker: true from selection::native(plan, "Time"),
        date_time_picker: true from selection::native(plan, "DateTimeLocal"),
        tab_strips: true from selection::segments(plan, Role::Tablist, Role::Tab, AccessibilitySelected),
        radio_strips: true from selection::segments(plan, Role::Radiogroup, Role::Radio, AccessibilityChecked),
        tab_sidebar: true from exact_core_link::plan_uses_native_tab_bar(plan)
            && exact_core_link::plan_uses_sidebar_tabs(plan),
        tab_presentation: true [hint] derived(base.tab_sidebar && plan.resources.iter().any(|r| exact_core_plan::geometry_tab_presentation(plan, r))),
        sidebar_menus: true derived(base.tab_sidebar
            && (selection::tab_menus(plan) || selection::tab_contexts(plan))),
        sidebar_drops: true derived(base.tab_sidebar && selection::tab_drops(plan)),
        choice_states: true from selection::native_property(plan, &[
            AccessibilityChecked, AccessibilityPressed, AccessibilitySelected,
        ]),
        button_spinner: true from exact_core_plan::button_spinner(plan),
        section_disclosures: true from presentation::has_section_disclosures(plan),
        disclosures: true from selection::native_property(plan, &[AccessibilityExpanded]),
        vectors: true from selection::native(plan, "Svg"),
        template_icons: true from exact_apple_stamp::vectors::has_templates(plan),
        vector_metrics: true derived(base.vectors && exact_core_plan::native_tables::bound_vector_metrics(plan)),
        selection_colours: true from !config.uniform && exact_core_link::appkit_selection_colours(plan),
        system_backgrounds: true from !config.uniform && !exact_core_link::appkit_system_colours(plan,false).is_empty(),
        vector_colours: true derived(base.vectors && (base.selection_colours || !exact_vector::appkit_system_colors(plan).is_empty() || !exact_core_link::appkit_system_colours(plan,true).is_empty())),
        vector_dashes: true derived(base.vectors && exact_vector::has_live_dashes(plan, exact_vector::Catalogue::Appkit)),
        vector_loops: true derived(base.vectors && exact_vector::has_loops(plan, exact_vector::Catalogue::Appkit)),
        transport: true from !plan.fetches.is_empty(),
        clock: true from selection::clock(plan),
        frame_timers: true from selection::frame_timers(plan),
        image_role: true => "macosHasImageRole" from plan.nodes.iter().any(|node|
            can_have_role(plan, &node, Role::Image.name())),
        heading: true => "macosHasHeading" from plan.bindings.iter().any(|b| {
            b.is_prop(PropId::AccessibilityRole)
                && b.direct_text(plan).is_none_or(|r| r == exact_scene::Role::Heading.name())
        }),
        test_identifiers: true [standard_library] => "macosHasTestIdentifiers" from selection::test_identifiers(plan),
        router: true => "macosHasRouter" from plan.router.is_some(),
        route_sheets: true [hint] derived(base.router && selection::route_sheets(plan)),
        route_inspectors: false [hint] from selection::attached_inspectors(plan),
        menus: true [hint] derived(base.shortcuts || selection::menu_commands(plan)
            || ["dock", "status", "search"].iter().any(|word| plan_uses_menu_placement(plan, word))
            || selection::native_property(plan, &[PropId::MenuRemove, PropId::MenuKeys])),
        selection_actions: true [hint] derived(base.field && selection::selection_actions(plan)),
        dock: true,
        status_items: true,
        status_panels: true,
        search_menu: true,
        menu_submenus: true => "macMenuSubmenus" from menu_popovers(plan, menus::Placement::Bar),
        page_menus: true from menu_popovers(plan, menus::Placement::Page),
        menu_palettes: true from role_inside(plan, "menuitemradio", "group"),
        menu_groups: true => "macMenuGroups" derived(menu_groups(plan, base.page_menus)),
        menu_alternates: true => "macMenuAlternates",
        menu_only: true => "macosHasMenuOnly",
        tooltips: true [hint] from selection::native_property(plan, &[PropId::Title]),
        tab_indices: true [hint] from selection::native_property(plan, &[PropId::TabIndex]),
        return_presses: true [hint] from plan.bindings.iter().any(|b| {
            b.is_prop(PropId::ReturnPresses) && b.direct_text(plan) != Some("default")
        }),
        retain_focus: true [hint] from selection::native_property(plan, &[PropId::RetainFocus]),
        dialogs: true [shown] => "macosHasDialogs",
        prompt_fields: true,
        alert_default: true [hint] from selection::alert_default(plan),
        critical_alerts: true from exact_core_plan::critical_alert(plan),
        alert_icon: true,
        alert_checkboxes: true,
        dialog_commands: true from exact_core_link::dialog_commands_required(plan),
        // The minimal engine pops the stack without a look at the page's own Back control.
        back_guards: true [hint, input] from exact_core_plan::back_guards_required(plan),
        dialog_sheets: true,
        toggle_events: true => "macosHasToggleEvents" from handles(plan, &[Toggle]),
        shortcuts: true from selection::native_property(plan, &[PropId::AccessibilityKeyShortcuts]),
        menu_shortcuts: true,
        pad_buttons: true from selection::pad_buttons(plan),
        opening_keys: false,
        keyboard_navigation: false => "macKeyboardNavigation" from config.keyboard_navigation,
        ordered_keys: false => "macOrderedKeys",
        prepare_editor: false,
        select_text: true,
        field_selection: true,
        popover_range: true from exact_core_plan::native_tables::popover_range(plan),
        textarea_input: true,
        marked_input: true,
        composition_start: true from handles(plan, &[Compositionstart]),
        document_selection: true,
        label_selection: false,
        range_frame: true derived(base.field && base.archive_plan.range_frames),
        replace_text: true,
        context_menus: true [shown],
        menu_titles: true from crate::menu_titles::languages(plan, &config.lang)
            .iter().any(|lang| !crate::menu_titles::for_language(lang).is_empty()),
        menu_languages: true from plan.locales.len() > 1,
        menu_language_choice: true derived(base.menu_titles && base.menu_languages && plan.chooses_locale()),
        protocol_handlers: true,
        embedded_routes: false from embeds_routes(plan),
        mac_file_read: false,
        mac_file_open: false from !config.viewers.is_empty(),
        multi_window: true [standard_library] => "macosHasMultiWindow" from exact_core_link::plan_uses_open_window(plan)
            || !plan.route_windows.is_empty()
            || plan_uses_window_links(plan)
            || !config.documents.is_empty()
            || !config.viewers.is_empty()
            || embeds_routes(plan),
        named_windows: true => "macosHasNamedWindows" from exact_core_plan::native_tables::plan_uses_named_windows(plan),
        host_commands: true [hint, standard_library] derived(base.reveal || base.non_scroll_commands(plan)),
        share: true from exact_core_plan::share_required(plan),
        share_template: false [hint] from exact_apple_stamp::classify::unlinked_template(plan).is_some(),
        open_url: true from exact_core_plan::open_url_required(plan),
        url_queries: true from exact_core_plan::calls_command(plan, "canOpenURL"),
        url_replies: true from url_replies(plan),
        indicator_flash: true from exact_core_plan::calls_command(plan, "flashScrollIndicators"),
        reveal: true from exact_core_link::plan_uses_element_scroll(plan)
            || exact_core_plan::lists::uses_selection(plan),
        window_commands: true from exact_core_link::plan_uses_window_commands(plan),
        page_zoom: true from uses_page_zoom(plan),
        nav_chrome: true [hint] => "macosHasNavChrome" from selection::navigation_chrome(plan)
            || plan.pane_slots().next().is_some(),
        navigation_scroll: true,
        hidden_bars: true from selection::hidden_bars(plan),
        clear_bars: true from selection::clear_bars(plan),
        fullscreen_toolbar: true derived(base.hidden_title && config.window.traffic_lights && base.hidden_bars
            && (plan.routes.iter().any(|r| r.presentation == exact_plan::RoutePresentation::FullScreen)
                || plan.bindings.iter().any(|b| b.is_prop(PropId::NavigationPresentation)
                    && !exact_apple_stamp::popovers::all_closed_words(plan, &b, |s| s != "fullscreen")))),
        wordmark: true from selection::headers::controls(plan).wordmark,
        header_select: true from selection::headers::controls(plan).select,
        header_subtitle: true from selection::header_subtitle(plan),
        search_controls: true [hint] from selection::search_controls(plan),
        header_search: true derived(base.nav_chrome && base.field && selection::header_search(plan)),
        first_click: true from plan.bindings.iter()
            .any(|b| b.is_prop(PropId::Href) && b.direct_text(plan) != Some(""))
            || ["Button", "Pressable"].iter().any(|kind| selection::native(plan, kind))
            || exact_core_plan::native_tables::listeners(plan, Press)
                .any(|(_, node)| [NodeType::View as u8, NodeType::Text as u8].contains(&node.node_type))
            || exact_core_plan::app_region(plan),
        app_region: true from exact_core_plan::app_region(plan),
        hrefs: true [shown] => "macosHasHrefs" from selection::hrefs(plan),
        links: true => "macosHasLinks" from selection::appkit::links(plan),
        external_links: true from exact_core_plan::plan_uses_hrefs(plan),
        link_titles: true from selection::appkit::titled_links(plan),
        drag_files: true from selection::drag_files(plan),
        drag_links: true from selection::drag_links(plan),
        private_drags: true from plan.nodes.iter().any(|n| exact_core_plan::native_tables::private_item(plan, &n).is_some()),
        file_drops: true [shown] from plan.bindings.iter()
            .any(|b| b.is_prop(PropId::DropAccept) && b.direct_text(plan).is_some_and(exact_core_plan::file_drop_filter)),
        local_drops: true derived(base.file_drops || selection::local_drops(plan)),
        module_launch: false,
        rust_streams: false,
        native_slots: false from exact_core_link::plan_uses_native_slots(plan),
        picked_files: false,
        spring_links: true from selection::native_property(plan, &[PropId::Springload]),
        material: true [hint] => "macosHasMaterial" from exact_core_link::plan_uses_material(plan)
            || exact_core_link::plan_uses_glass_button(plan),
        sized_switch: true [hint] from sized_control(plan, exact_schema::text::ControlSample::Switch),
        sized_checkbox: true [hint] from sized_control(plan, exact_schema::text::ControlSample::Checkbox),
        sized_button: true from sized_control(plan, exact_schema::text::ControlSample::Button),
        sized_field: true [hint] from sized_control(plan, exact_schema::text::ControlSample::Field),
        sized_select: true [hint] from sized_control(plan, exact_schema::text::ControlSample::Select),
        button_face: true [hint] from exact_core_link::plan_uses_button_face(plan),
        shrinking_titles: true from exact_core_plan::shrinking_titles(plan),
        button_shape: true derived(base.button_face && plan.nodes.iter().any(|node|
            exact_core_plan::button(plan, &node) && exact_core_plan::node_bindings(plan, &node)
                .any(|b| b.written && b.is_style(StyleId::ControlCornerStyle)))),
        button_accent: true derived(base.button_face && uses_button(plan, "push-accent")),
        button_tint: true derived((base.markdown_editor || base.button_face
            && (uses_button(plan, "push-accent") || uses_button(plan, "glass-accent")))
            && (exact_core_link::plan_uses_accent_color(plan) || exact_core_link::app_accent(plan).is_some())),
        box_shadow: true [hint] from exact_core_link::plan_uses_box_shadow(plan),
        gradient: true from exact_core_link::plan_uses_gradient(plan),
        text_selection: true from exact_core_plan::uses_text_selection(plan),
        selection_groups: true derived(base.text_selection && exact_core_plan::uses_appkit_selection_group(plan)),
        selectable_articles: true derived(base.text_selection && selection::selectable_articles(plan)),
        paragraph_links: true derived(base.archive_plan.markdown_runs && presentation::uses_paragraph_links(plan, AdmissionHost::AppKit)),
        text_decorations: false from selection::text_decorations(plan),
        inline_paragraphs: true derived(base.archive_plan.markdown_runs || base.text_decorations || selection::inline_paragraphs(plan)),
        inline_pills: true => "macosHasInlinePills" from selection::appkit::inline_pills(plan),
        run_room: true from exact_core_plan::pads_runs(plan),
        run_symbol: true from exact_core_plan::symbol_runs(plan),
        transform: true [hint],
        fades: true [hint] from exact_core_link::plan_uses_animations(plan),
        timelines: false,
        view_timelines: false => "macViewTimelines",
        scroll_timelines: false,
        drag_timelines: false from exact_core_link::plan_uses_drag_timelines(plan),
        press_look: true [hint] from exact_core_link::plan_uses_press_feedback(plan),
        press_cues: true [hint] from selection::press_haptics(plan),
        haptic_commands: true from exact_core_plan::haptic_commands_required(plan),
        scale_keyframes: true => "macScaleKeyframes" derived(base.fades && exact_core_link::appkit_scale_keyframes(plan)),
        scale_pairs: true => "macScalePairs" derived(base.fades && exact_core_link::appkit_scale_pairs(plan)),
        transitions: true,
        list_transitions: true => "macListTransitions" from presentation::uses_list_transition(plan),
        layout_transitions: true,
        height_transitions: true from presentation::uses_height_transition(plan),
        hover: true [input] => "macosHasHover" from handles(plan, &[Hover]) || exact_core_plan::hover_looks(plan),
        hover_record: true from plan.takes_event_record(Hover, 1),
        hover_pointer: true => "macHoverPointer" from plan.handlers.iter().any(|h| plan.hover_pointer(h)),
        run_hover: true from selection::appkit::hovered_runs(plan),
        pointer: true [input],
        reorder: false,
        lifts_selection: false from exact_core_plan::lists::lifts_selections(plan),
        long_presses: false => "macosHasHolds" from handles(plan, &[Longpress]),
        swipes: false => "macosHasSwipes" from handles(plan, &[Swipeleft, Swiperight, Longpress])
            || has_style(plan, StyleId::DragTimeline)
                && exact_core_link::plan_uses_drag_timelines(plan)
                && !contract::drags::dragged(plan).is_empty()
            || exact_core_plan::native_tables::listeners(plan, Panrelease)
                .any(|(_, node)| presentation::may_recognize_pan(plan, &node)),
        wheel: true from handles(plan, &[Wheel]),
        changes_swipes: false => "changesSwipes" derived(base.swipes && presentation::changes_swipes(plan)),
        swipe_cues: false derived(base.swipes && presentation::trackpad_swipe_cues(plan)),
        history_swipe: true from handles(plan, &[Historyswipe]),
        mouse_press: true [input] => "macMouseValues" derived(base.archive_plan.list_selection || plan.reads_mouse_record()),
        double_clicks: true [shown] from handles(plan, &[Dblclick]),
        context_events: true => "macContextEvents" from plan.takes_event_record(Contextmenu, 0),
        text_menus: true derived(plan.nodes.iter().enumerate().any(|(i, node)| {
            exact_core_plan::text_context_menu(plan, &node)
                && (base.tier2 || !exact_core_plan::selectable_text::<{ u32::MAX }>(
                    plan, exact_plan::NodesId(i as u32), AdmissionHost::AppKit,
                ))
        })),
        character_ranges: true from plan.names_character(),
        key_caps: true => "macKeyCaps" from plan.optional_fields("KeyboardEvent").any(|f| f == r#"getModifierState("CapsLock")"#),
        pointer_caps: true => "macPointerCaps" from ["MouseEvent", "PointerEvent"].into_iter()
            .any(|record| plan.optional_fields(record).any(|f| f == r#"getModifierState("CapsLock")"#)),
        press_pointer: true => "macPressPointer" from plan.optional_fields("MouseEvent").any(|f| f == "pointerType"),
        event_facts: true from plan.reads_event_facts()
            || plan.handlers.iter().any(|h| plan.hover_pointer(h))
            || plan.optional_fields("PointerEvent").any(|name| !matches!(name, "isPrimary" | "characterRange")),
        pointer_movement: true => "macPointerMovement" from plan.optional_fields("PointerEvent")
            .any(|name| matches!(name, "movementX" | "movementY")),
        pointer_target: true => "macPointerTarget" from plan.optional_fields("PointerEvent").any(|name| name == "target"),
        key_target: true => "macKeyTarget" from plan.optional_fields("KeyboardEvent").any(|name| name == "target"),
        definitions: false from local::shows_definitions(plan),
        focus_events: true => "macFocusEvents" from handles(plan, &[Focusin, Focusout])
            // A field reports its own editing. Any other element is seen by the window alone.
            || [Focus, Blur].iter().any(|&event| exact_core_plan::native_tables::listeners(plan, event)
                .any(|(_, node)| node.node_type != NodeType::TextInput as u8))
            // The element before a field can be any other one.
            || plan.reads_focus_pairs(),
        focus_pairs: true => "macFocusPairs" from plan.reads_focus_pairs(),
        field_keys: true [input] derived(base.key_capture || base.focus_events || handles(plan, &[Key, Keyup, Focus, Blur])),
        key_releases: true from handles(plan, &[Keyup]),
        modifier_keys: true from handles(plan, &[Key, Keyup, Keycapture]),
        editor_keys: true,
        // A field, Tab or a bound list answers a key after the app, which can prevent it.
        held_keys: true,
        key_capture: true from handles(plan, &[Keycapture]),
        list_delete: true from handles(plan, &[Delete]),
        field_paste: true from selection::paste(plan),
        list_paste: false from exact_core_plan::lists::uses_paste(plan),
        private_paste: false from local::pastes_private_items(plan),
        list_menus: false from exact_core_plan::lists::uses_menu(plan),
        focus_ring_override: true [hint] from config.store || exact_core_plan::uses_focus_ring_override(plan),
        audio: false [hint] from exact_core_plan::native_tables::uses_audio(plan),
        video: true [hint] from exact_core_link::plan_uses_video(plan),
        video_controls: false derived(base.video && exact_core_link::plan_uses_video_controls(plan)),
        video_seeks: false from (exact_core_link::plan_uses_video(plan) || exact_core_plan::native_tables::uses_audio(plan))
            && exact_core_plan::calls_command(plan, "fastSeek"),
        video_start: false [shown] from exact_core_plan::native_tables::video_start(plan),
        video_poster: false [shown] from exact_core_plan::native_tables::video_poster(plan),
        video_part: false [shown] from exact_core_plan::native_tables::video_parts(plan).next().is_some(),
        video_picture: false [shown] from exact_core_link::plan_uses_video(plan)
            && (exact_core_plan::native_tables::drives_picture(plan)
                || exact_core_plan::native_tables::picture_button(plan, true)),
        video_reports: false [shown] from exact_apple_stamp::classify::unlinked_video_events(plan).is_some(),
        webview: false [hint, standard_library] from crate::reader::selected(plan),
        prewarm_reader: false derived(config.prewarm_reader && base.webview
            && plan.nodes.iter().filter(|n| n.node_type == NodeType::WebView as u8).count()
                > base.illustrations.len()),
        reader_find: false derived(base.webview && exact_core_plan::opens_find(plan)),
        native_views: false [shown] from local_views || exact_core_link::plan_uses_native_views(plan),
        worlds: false,
        surfaces: false,
        surface_colours: false from plan.has_surface_colors(),
        surface_editor: false from exact_apple_tool::build::surface_editor(plan),
        shaders: false from exact_apple_tool::build::has_shader(plan),
        surface_events: false [shown] from exact_apple_tool::build::hears_surfaces(plan),
        origin: false => "macosUsesOrigin",
        workspace: true from config.workspace.is_some(),
        document: false from !config.documents.is_empty(),
        workspace_activation: false,
        styled_measure: true,
        tier2: false from config.uniform || selection::needs_tier2_text(plan),
        uniform: false => "macosIsUniform" from config.uniform,
    }
}

impl SelectedPlan {
    /// Finish archive selection and return the generated links for this plan.
    pub fn core_links(&mut self, plan: &Plan) -> Result<String, crate::MacosAdmissionRefusal> {
        if let Some(links) = self.release_links.take() {
            return links;
        }
        let mut gaps = Default::default();
        self.archive_plan
            .emit_links(
                plan,
                self.tier2,
                self.native_hints.then_some(self.scene_admission),
                &mut gaps,
            )
            .map_err(|raw| crate::admit::link_refusal(plan, raw, gaps))
    }

    pub(crate) fn non_scroll_commands(&self, plan: &Plan) -> bool {
        self.archive_plan.canvas_capture
            || self.share
            || self.open_url
            || self.url_queries
            || self.url_replies
            || self.archive_plan.mac_show_file
            || self.archive_plan.show_picker
            || self.archive_plan.mac_text_export
            || self.archive_plan.document_commands
            || self.video_seeks
            || self.video_picture
            || exact_core_link::plan_closes_window(plan)
            || exact_core_link::plan_uses_host_commands(plan)
    }

    pub(crate) fn mac_prefix(&self) -> &'static str {
        if self.worker_engine {
            "exact_worker_"
        } else {
            "exact_mac_"
        }
    }

    /// The entries that the session view calls, those of a collection's engine included.
    pub(crate) fn view_prefix(&self) -> &'static str {
        match (self.origin, &self.account) {
            (true, Some(_)) => "exact_account_view_",
            (true, None) => "exact_origin_view_",
            (false, _) => self.session_prefix(),
        }
    }

    pub(crate) fn session_prefix(&self) -> &'static str {
        CapturedInputs::session_prefix(self.captured, self.worker_engine)
    }

    pub(crate) fn search_tokens(&self) -> bool {
        self.archive_plan.search_tokens && self.field && self.native_hints
    }

    pub(crate) fn has_window_registry(&self) -> bool {
        self.nav_chrome || self.material || self.router || self.multi_window || self.workspace
    }

    pub(crate) fn toolbar_menus(&self) -> bool {
        self.context_menus && self.native_hints && self.has_window_registry()
    }

    pub(crate) fn has_menu_host(&self) -> bool {
        self.dialogs || self.menus || self.shortcuts || self.context_menus
    }

    /// Whether drops or file inputs give the app copies of files, or a module can read what a
    /// paste gives it.
    pub(crate) fn imports_files(&self) -> bool {
        self.file_drops || self.archive_plan.file_picker || (self.picked_files && self.field_paste)
    }

    /// Whether a button of the page can open a pull-down menu.
    pub(crate) fn opens_page_menus(&self) -> bool {
        self.page_menus && self.dialogs && self.native_hints
    }

    pub(crate) fn collects_menu_rows(&self) -> bool {
        self.native_hints
            && (self.context_menus
                || self.page_menus
                || self.menu_submenus
                || (self.status_items && self.dialogs))
    }

    pub(crate) fn worker_needs_faces(&self) -> bool {
        self.font_families
            || self.worker_font_weights.is_empty()
            || self.worker_font_weights.iter().any(|w| w % 100 != 0)
    }

    pub fn segmented_controls(&self) -> bool {
        self.tab_strips || self.radio_strips
    }
}

/// Target triple for native Apple Silicon / Intel macOS builds.
pub fn macos_target_triple() -> &'static str {
    cfg!(target_arch = "x86_64")
        .then_some("x86_64-apple-darwin")
        .unwrap_or("aarch64-apple-darwin")
}

/// The conditions of the shared Swift sources that hold for a selection.
pub fn swift_defines(selected: &SelectedPlan) -> Vec<String> {
    swift_conditions(selected)
        .flat_map(|name| ["-D".to_owned(), name.to_owned()])
        .collect()
}

pub(crate) fn swift_conditions(selected: &SelectedPlan) -> impl Iterator<Item = &'static str> {
    let shown = selected.captured.is_some_and(|c| c.shown);
    [
        (shown, "CAPTURED_SHOWN"),
        (selected.archive_plan.reader_fetch, "READER_ILLUSTRATIONS"),
        (selected.archive_plan.reader_selection, "READER_SELECTION"),
        (selected.system_backgrounds, "MAC_SYSTEM_BACKGROUNDS"),
        (selected.vector_colours, "VECTOR_SYSTEM_COLOURS"),
        (selected.vector_dashes, "VECTOR_DASHES"),
        (selected.vector_loops, "VECTOR_LOOPS"),
    ]
    .into_iter()
    .filter_map(|(holds, name)| holds.then_some(name))
}

/// Swift target triple for `xcrun --sdk macosx swiftc`.
pub fn swift_target_triple(minimum_os: &str) -> String {
    let arch = cfg!(target_arch = "x86_64")
        .then_some("x86_64")
        .unwrap_or("arm64");
    format!("{arch}-apple-macos{minimum_os}")
}

/// Select the single staticlib archive, scene catalogue, and Swift feature flags for `plan`.
pub fn select_for_plan(plan: &Plan, config: &MacosAppConfig, release: bool) -> SelectedPlan {
    select_host(plan, config, release, Session::App)
}

pub(crate) fn select_host(
    plan: &Plan,
    config: &MacosAppConfig,
    release: bool,
    session: Session,
) -> SelectedPlan {
    use exact_apple_tool::build::native_views::local;
    select_with_modules(
        plan,
        config,
        release,
        local::has_views(plan),
        local::has_calls(plan),
        session,
        false,
    )
}

pub(crate) fn embeds_routes(plan: &Plan) -> bool {
    local::mounts_routes(plan)
        || plan.bindings.iter().any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == PropId::NativeViewModuleName as u16
                && selection::literal_string(plan, b.expr) == Some("route-panel")
        })
}

pub(crate) fn url_replies(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, n| name == "openURL" && n == 2)
}

pub(crate) fn uses_page_zoom(plan: &Plan) -> bool {
    exact_core_plan::calls_command(plan, exact_core_plan::PAGE_ZOOM_COMMAND)
}

fn only_blank_links(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    plan.nodes.iter().all(|node| {
        last_prop(plan, &node, PropId::Href).is_none()
            || (!exact_core_plan::handles(plan, &node, EventKind::Press)
                && last_prop(plan, &node, PropId::Target)
                    .and_then(|b| selection::literal_string(plan, b.expr))
                    .is_some_and(|target| target.eq_ignore_ascii_case("_blank")))
    })
}

fn handles(plan: &Plan, events: &[EventKind]) -> bool {
    plan.handlers.iter().any(|h| events.contains(&h.event))
}

/// Whether an element without a press listens for a double-click. It then takes the pointer
/// itself.
fn double_clicks_unpressed(plan: &Plan) -> bool {
    exact_core_plan::native_tables::listeners(plan, EventKind::Dblclick).any(|(_, node)| {
        node.node_type != NodeType::Pressable as u8
            && !exact_core_plan::handles(plan, &node, EventKind::Press)
    })
}

fn can_have_role(plan: &Plan, node: &exact_plan::NodesRow, role: &str) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    last_prop(plan, node, PropId::AccessibilityRole).is_some_and(|binding| {
        let mut found = false;
        let closed = exact_core_plan::closed_string_words(plan, &binding, |name| {
            found |= matches!(Role::authored(name), Ok(Some(r)) if r.name() == role);
        });
        found || !closed
    })
}

/// The world of a `canvas` that names none. An app lists this name for its updates, so a plan
/// whose canvases all name a world keeps one name whatever `app.json` declares.
fn default_world<'a>(plan: &Plan, config: &'a MacosAppConfig) -> &'a str {
    let unnamed =
        |n: exact_plan::NodesRow| n.node_type == NodeType::Canvas as u8 && n.surface.is_none();
    let world = config.default_world.as_deref();
    world
        .filter(|_| plan.nodes.iter().any(unnamed))
        .unwrap_or("world")
}

fn has_style(plan: &Plan, id: StyleId) -> bool {
    plan.bindings.iter().any(|b| b.is_style(id))
}

impl SelectedPlan {
    /// A list that takes the focus and answers keys as AppKit's table does.
    pub(crate) fn list_keys(&self) -> bool {
        self.archive_plan.list_selection || self.sidebar_list
    }

    /// The display settings that the app reads, in the bits of the preference report.
    pub(crate) fn display_preferences(&self) -> u32 {
        [
            (self.reduced_motion, 0),
            (self.reduced_transparency, 1),
            (self.contrast, 2),
            (self.color_differentiation, 19),
            (self.show_borders, 20),
        ]
        .into_iter()
        .map(|(reads, bit)| u32::from(reads) << bit)
        .sum()
    }
}

/// Whether a button can have a style that AppKit draws as `look`.
fn uses_button(plan: &Plan, look: &str) -> bool {
    plan.bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ButtonStyle))
        .any(|b| {
            let mut accent = false;
            let closed = exact_core_plan::closed_words(plan, &b, |name| {
                accent |= exact_schema::button_style(name)
                    .is_some_and(|style| style.macos.trim_start_matches('~') == look);
            });
            accent || !closed
        })
}

pub(crate) enum Session {
    App,
    /// A local collection, whose session takes no window readings.
    Origin,
    Account,
    Embedded,
}

pub(crate) fn select_with_modules(
    plan: &Plan,
    config: &MacosAppConfig,
    release: bool,
    local_views: bool,
    app_modules: bool,
    session: Session,
    widget_values: bool,
) -> SelectedPlan {
    let mut s = SelectedPlan::from_plan(plan, config, release, local_views, app_modules);
    if s.fades {
        let (named, view) = exact_apple_tool::build::timelines(plan);
        s.timelines = named || view;
        s.view_timelines = s.scroll && view;
        s.scroll_timelines =
            s.scroll && (view || named && has_style(plan, StyleId::ScrollTimelineName));
    }
    // The account view posts a press. Core resolves the window target itself.
    // AppKit's href handler would send a native event this view cannot take.
    if matches!(session, Session::Account)
        && s.hrefs
        && s.multi_window
        && !s.external_links
        && only_blank_links(plan)
    {
        s.hrefs = false;
    }
    let images = s.archive_plan.images;
    let has_prop = |prop| selection::native_property(plan, &[prop]);
    let context_popover = has_prop(PropId::ContextPopover);
    use exact_plan::EventKind::*;
    s.context_menus = context_popover || handles(plan, &[Contextmenu]);
    s.archive_plan.mac_paragraph_menus =
        s.text_selection && s.context_menus && paragraph_menus(plan);
    s.dialogs = selection::alerts(plan)
        || s.dialog_commands
        || s.toggle_events
        || context_popover
        || s.archive_plan.interest;
    if matches!(session, Session::Embedded) {
        s.embedded_session = true;
        s.scene_admission = true;
        s.archive_plan.ibex_carrier = false;
        s.dialog_commands = s.dialogs;
    }
    s.dialog_sheets = s.dialogs && selection::dialog_sheet(plan);
    s.prompt_fields = s.dialogs && s.field && selection::prompt_fields(plan);
    s.alert_icon = s.dialogs && images && exact_core_plan::alert_icon(plan);
    s.alert_checkboxes = s.dialogs && s.form_controls && exact_core_plan::alert_checkboxes(plan);
    (s.layout_transitions, s.transitions, s.transform) = selection::appkit::motion(plan);
    s.native_chain |= s.auxiliary_areas;
    (s.window_content_insets, s.screen_insets) = if s.auxiliary_areas {
        (true, true)
    } else {
        selection::appkit_window_insets(plan)
    };
    if matches!(session, Session::Origin | Session::Account) {
        s.archive_plan.mac_margins = false;
        s.window_corners = false;
    }
    s.viewport = s.archive_plan.mac_margins
        || s.page_zoom
        || s.system_scheme
        || s.window_corners
        || s.window_content_insets
        || s.screen_insets
        || selection::appkit_viewport(plan);
    s.reorder = s.virtual_lists && selection::appkit::single_list_reorder(plan);
    s.pointer = s.reorder
        || s.archive_plan.pinch
        || s.swipes
        || s.wheel
        || s.history_swipe
        || handles(
            plan,
            &[Pan, Pointerdown, Pointermove, Pointerup, Pointercancel],
        )
        || s.double_clicks && double_clicks_unpressed(plan)
        || has_style(plan, StyleId::Cursor);
    s.image_events = exact_apple_tool::build::ImageEvents::select(plan, images, false);
    let command = |wanted: &str| exact_core_plan::calls_command(plan, wanted);
    let listens = |kind: NodeType| {
        exact_core_plan::native_tables::listeners(plan, Selectionchange)
            .any(|(_, node)| node.node_type == kind as u8)
    };
    let text_ranges = s.archive_plan.text_ranges;
    s.replace_text = s.field && (text_ranges || command("setRangeText") || command("format"));
    s.textarea_input = s.textarea && selection::textarea_input(plan);
    s.field_selection = s.field
        && (text_ranges
            || command("setSelectionRange")
            || listens(NodeType::TextInput)
            || (command("setRangeText") && plan.takes_event_record(Input, 1)));
    s.document_selection =
        s.text_selection && (command("removeAllRanges") || listens(NodeType::Text));
    // A shaped label takes a selection without `user-select`.
    s.label_selection = s.tier2 && command("removeAllRanges");
    if s.field {
        let mut inputs = plan
            .nodes
            .iter()
            .filter(|node| {
                node.node_type == NodeType::TextInput as u8
                    && selection::control_kind(plan, node) != Some(exact_schema::ControlKind::Color)
            })
            .flat_map(|node| node.handlers.iter())
            .map(|id| plan.handler(id))
            .filter(|handler| handler.event == Input)
            .peekable();
        s.marked_input = inputs.peek().is_some();
        s.archive_plan.composition |= s.marked_input && plan.takes_record(inputs, 1, |_| true);
    }
    let selection_input = s.textarea_input || s.field_selection || s.document_selection;
    s.workspace_columns = config.workspace_columns(plan).unwrap_or_default();
    s.archive_plan.mac_table = !s.workspace_columns.is_empty();
    s.workspace_save = config.workspace_save(plan).unwrap_or_default();
    s.archive_plan.mac_save = s.workspace_save.is_some();
    s.workspace_activation = s.archive_plan.mac_table && s.double_clicks;
    s.workspace_counts =
        s.workspace && !s.archive_plan.mac_table && presentation::has_grouped_counts(plan);
    let needs = s.requirements();
    let audio = exact_apple_tool::admit::Playback::foreground_audio(plan, s.video_seeks);
    let shown = selection_input || needs.shown || needs.input || audio.audio_reports;
    s.native_events = shown;
    s.native_hints = shown
        || needs.hint
        || has_prop(PropId::NavigationHistory)
        || s.image_events.any()
        || selection::shared_native_hints(plan)
        || node_has(plan, NodeType::TextInput, PropId::Type)
        // The minimal engine does not tell the host that a text takes a press.
        || exact_core_plan::native_tables::listeners(plan, Press)
            .any(|(_, node)| node.node_type == NodeType::Text as u8)
        // The field's flags tell the host that the page has no value to write.
        || selection::field_without_value(plan);
    // The minimal engine leaves the header in the page. The other one takes it out, so its
    // controls need the toolbar.
    s.wordmark &= s.native_hints && images;
    s.header_subtitle &= s.native_hints;
    s.archive_plan.title_segments &= s.native_hints;
    // The row, its reader and the drawing file need the dialog host and the native tables.
    s.archive_plan.apple_backdrop &= s.dialogs && s.native_hints;
    if s.native_hints && !s.nav_chrome {
        let controls = selection::headers::controls(plan);
        s.nav_chrome = controls.action
            || controls.search
            || controls.segments
            || controls.select
            || s.wordmark;
        s.header_search = s.field && controls.search;
    }
    s.nav_chrome |= s.archive_plan.bar_placement;

    s.captured =
        CapturedInputs::for_plan(plan, s.clock || s.dialog_commands, s.scroll, false, shown);
    let piece = match s.captured {
        Some(c) if c.clock || s.scroll || needs.input || s.dialog_commands => "inputs",
        Some(_) => "shown",
        None if s.transport => "transport",
        None => "session",
    };
    // The uniform renderer reads the rows of vectors and of native looks in every app.
    let catalogue = scene_catalogue(
        s.vectors || s.uniform,
        s.scene_admission,
        s.native_hints || s.uniform,
        s.typography,
        images,
    );

    for (index, split) in plan.route_splits.iter().enumerate() {
        let choice = plan.pane_slots().any(|(row, _)| row == index);
        if choice || split.max_pane > split.min_pane {
            let route = plan.routes.get(split.route.0 as usize).unwrap();
            s.split_preferences
                .push((split.route.0 + 1, plan.str(route.name).to_owned(), choice));
        }
    }
    s.route_dividers.extend(
        plan.route_splits
            .iter()
            .filter(|r| r.max_pane > r.min_pane)
            .map(|r| (r.route.0 + 1, r.width, r.min_pane, r.max_pane)),
    );
    s.archive_plan = CoreArchivePlan {
        target: macos_target_triple().to_owned(),
        deployment_target: Some(config.minimum_os.clone()),
        catalogue,
        piece: piece.to_owned(),
        gestures: s.reorder || s.swipes,
        selection_events: selection_input,
        host_requires_std: s.vertical_text
            || selection_input
            || needs.standard_library
            || !s.route_dividers.is_empty(),
        mac_store: config.store.then(|| "store.rs".into()),
        mac_store_sources: if config.store && config.store_sources.is_empty() {
            exact_core_plan::app_sources(plan)
        } else {
            config.store_sources.clone()
        },
        playback: exact_apple_tool::admit::Playback {
            audio_level: exact_apple_tool::admit::reads_audio_level(plan).unwrap_or(false),
            video_seek: s.video && s.video_seeks,
            video_start: s.video_start,
            poster: s.video_poster,
            part: s.video_part,
            picture: s.video_picture,
            video_reports: s.video_reports,
            video_seeked: exact_apple_stamp::classify::video_handles(plan, EventKind::Seeked),
            video_ticks: exact_apple_stamp::classify::video_handles(plan, EventKind::Timeupdate),
            ..audio
        },
        ..s.archive_plan
    };

    s.archive_plan.uikit.widget_values = widget_values;
    // Only a candidate for the minimal archive needs its engine links before
    // Swift selects the session constructor. Keep them for the archive build.
    if s.archive_plan.uses_no_std() {
        s.release_links = Some(s.core_links(plan));
    }
    s.no_std = s.archive_plan.uses_no_std();
    s.archive_plan.text_root =
        s.no_std && !config.any_expression && CoreArchivePlan::fixed_text_root(plan);
    // Every selected entry must accept a WorkerSession. Companions with
    // direct engine access stay on the ordinary captured session.
    s.worker_engine = config.worker_engine
        && !matches!(session, Session::Origin | Session::Account)
        && !widget_values
        && plan.module_events.is_empty()
        && !s.tab_presentation
        && !s.archive_plan.playback.audio_level
        && release
        && s.scroll
        && !s.no_std
        && (s.virtual_lists || config.workspace.is_some());
    let keys = exact_core_plan::native_tables::key_listeners(plan);
    let keyboard = s.key_capture || s.shortcuts || keys.any;
    s.editor_keys = s.field && s.key_capture || keys.editor;
    s.held_keys =
        s.editor_keys || s.keyboard_navigation || s.list_keys() && (s.key_capture || keys.any);
    s.select_text = s.host_commands && command("selectText");
    let can_focus = s.select_text
        || s.replace_text
        || selection::autofocus(plan)
        || (s.host_commands
            && exact_core_plan::any_command(plan, |name, argc| name == "focus" && argc != 0));
    s.prepare_editor = keyboard && can_focus && s.field && uses_shared_editor(plan);
    // A handler can remove its editor or change the first eligible listener
    // without issuing a focus command.
    s.ordered_keys = s.worker_engine
        && (keyboard || s.focus_events && s.menus)
        && (can_focus
            || s.focus_events
            || s.held_keys
            || (s.shortcuts && (s.field || keys.any))
            || keys.multiple
            || (s.host_commands
                && exact_core_plan::any_command(plan, |name, _| {
                    matches!(name, "focus" | "blur" | "setRangeText" | "format")
                })));
    s.archive_plan.mac_split_resize =
        s.worker_engine && (!s.route_dividers.is_empty() || s.archive_plan.pane_choice);
    s.archive_plan.mac_view_commands = s.worker_engine && local::has_view_commands(plan);
    s.archive_plan.mac_replacements = s.worker_engine && s.replace_text;
    s.archive_plan.mac_reader = s.worker_engine && s.webview;
    s.archive_plan.worker_haptics = s.worker_engine && s.haptic_commands;

    s.opening_cover = s.worker_engine
        && s.viewport
        && exact_core_plan::native_tables::opening_viewport_cover(plan);
    s.image_data = images && exact_apple_tool::build::uses_image_data(plan);
    if s.route_sheets {
        s.form_widths.extend(
            plan.route_form_widths
                .iter()
                .map(|s| (s.route.0 + 1, s.width)),
        );
        for (index, route) in plan.routes.iter().enumerate() {
            let first = plan
                .str(route.detents)
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .find(|word| !word.is_empty());
            if let Some(word) = first.filter(|word| exact_schema::detents::detent_word(word)) {
                s.route_heights.push((index as u32 + 1, word.to_owned()));
            }
        }
    }
    s.dock = s.menus && plan_uses_menu_placement(plan, "dock");
    s.menu_alternates = s.menus && plan_uses_menu_placement(plan, "alternate");
    s.menu_only = plan_uses_menu_placement(plan, "only");
    s.status_items = s.menus && plan_uses_menu_placement(plan, "status");
    s.status_panels = s.status_items && s.dialogs && menu_popovers(plan, menus::Placement::Status);
    s.search_menu = s.menus && s.header_search && plan_uses_menu_placement(plan, "search");
    s.opening_keys = s.worker_engine && (keyboard || can_focus);
    s.navigation_scroll =
        s.nav_chrome && s.scroll && (s.viewport || has_prop(PropId::NavigationScroll));
    let command_arrow = |keys: &str| {
        let keys = keys.to_ascii_lowercase();
        let modifiers = ["meta+", "cmd+", "command+"];
        let arrow = keys.contains("arrow")
            || keys.contains(['\u{f700}', '\u{f701}', '\u{f702}', '\u{f703}']);
        arrow && modifiers.iter().any(|m| keys.contains(m))
    };
    s.menu_shortcuts = s.shortcuts
        && ((s.nav_chrome && (selection::header_shortcuts(plan) || s.archive_plan.bar_placement))
            || plan.bindings.iter().any(|b| {
                b.is_prop(PropId::AccessibilityKeyShortcuts)
                    && b.direct_text(plan).is_none_or(command_arrow)
            }));
    s.styled_measure = !s.no_std;
    s
}
