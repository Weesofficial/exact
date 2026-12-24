//! Plan-level capability selection for macOS Core products (`LLP 1252`, `LLP 1258.001`, `P9`).

use crate::MacosAppConfig;
use exact_apple_tool::selection::appkit::{
    node_has, plan_uses_form_controls, plan_uses_menu_placement, plan_uses_segments,
    plan_uses_window_links, uses_shared_editor, worker_font_weights,
};
use exact_apple_tool::{
    build::{scene_catalogue, CapturedInputs, CoreArchivePlan},
    selection,
};
use exact_core_plan::{presentation, BindingKey};
use exact_plan::{EventKind, Plan};
use exact_schema::PropId::{AccessibilityChecked, AccessibilityPressed, AccessibilitySelected};
use exact_schema::{NodeType, PropId, StyleId};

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
            pub worker_font_weights: Vec<u32>,
            pub image_events: exact_apple_tool::build::ImageEvents,
            pub route_heights: Vec<(u32, String)>,
            pub form_widths: Vec<(u32, f64)>,
            pub reader_loads: Vec<usize>,
            pub reader_navigations: Vec<usize>,
            pub reader_messages: Vec<usize>,
            pub reader_closes: Vec<usize>,
            pub launch: Vec<String>,
            pub tooltip_delays: [Option<u16>; 2],
            pub(crate) world_selector: String,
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
            fn from_plan(
                $plan: &Plan, $config: &MacosAppConfig, $release: bool, $views: bool, $modules: bool,
            ) -> Self {
                use EventKind::*;
                let $base = Self {
                    archive_plan: CoreArchivePlan {
                        $($($core: $core_test,)?)*
                        ..Default::default()
                    },
                    $($($flag: $predicate,)?)*
                    reader_loads: crate::reader::listeners($plan, Load),
                    reader_navigations: crate::reader::listeners($plan, Navigate),
                    reader_messages: crate::reader::listeners($plan, Message),
                    reader_closes: crate::reader::listeners($plan, Close),
                    worker_font_weights: worker_font_weights($plan),
                    launch: $config.launch.clone(),
                    tooltip_delays: $config.tooltip_delays,
                    world_selector: exact_apple_tool::build::world_surface_selector($plan, "world"),
                    ..Self::default()
                };
                Self {
                    archive_plan: CoreArchivePlan {
                        $($($core: $archive,)?)*
                        ..$base.archive_plan
                    },
                    $($($flag: $derived,)?)*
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
                    mac_store, mac_store_package, mac_store_sources, data_actor, $($core,)*
                } = &self.archive_plan;
                let mut flags = std::collections::BTreeSet::new();
                let mut add = |name, enabled: bool| flags.extend(enabled.then_some(name));
                $(add(stringify!($flag), self.$flag);)*
                $(add(concat!("core.", stringify!($core)), *$core);)*
                add("data_actor", data_actor.is_some());
                add("image_load", self.image_events.load);
                add("image_error", self.image_events.error);
                add("captured_clock", self.captured.is_some_and(|c| c.clock));
                add("captured_shown", self.captured.is_some_and(|c| c.shown));
                add("store", mac_store.is_some() || mac_store_package.is_some() || !mac_store_sources.is_empty());
                add("launch", !self.launch.is_empty());
                add("tooltip_delays", self.archive_plan.interest && self.tooltip_delays != [None; 2]);
                add("route_heights", !self.route_heights.is_empty() || !self.form_widths.is_empty());
                add("reader", !self.reader_loads.is_empty() || !self.reader_navigations.is_empty()
                    || !self.reader_messages.is_empty() || !self.reader_closes.is_empty());
                flags
            }
        }
    };
}

selection_flags! {
    core {
        development: true from !release,
        images: true derived(base.vectors || selection::native(plan, "Image")),
        worlds: false,
        tier2: false derived(base.tier2),
        gestures: false,
        tier2_stress_lab: false,
        literal_colours: true from true,
        debug_info: false from release,
        appkit_host: true from true,
        mac_reader: false,
        reader_links: false [shown] derived(!base.reader_navigations.is_empty()),
        mac_table: false,
        list_selection: false [input] from exact_core_plan::lists::uses_selection(plan),
        mac_type_select: false [hint] from selection::native_property(plan, &[PropId::TypeSelect]),
        selection_events: true,
        composition: true [shown] from handles(plan, &[Compositionend]),
        mac_paste: true [shown] derived(base.field && handles(plan, &[Paste])),
        field_length: false,
        mac_replacements: false,
        mac_focus: true derived(base.focus_events),
        mac_text_export: false [shown] from exact_core_plan::text_export_required(plan),
        mac_export_check: false derived(base.archive_plan.mac_text_export
            || exact_core_plan::declares_text_export(plan)),
        markdown_runs: true [standard_library] from selection::markdown_labels(plan),
        geometry_observers: true [input] from handles(plan, &[Resize, Intersect]),
        host_requires_std: true,
        paint_order: true,
        positions: false,
        ibex_carrier: false from (!config.store || !config.store_sources.is_empty())
            && exact_core_plan::has_app_sources(plan),
        app_http: false,
        app_modules: false from app_modules,
        app_module_views: false from local_views,
        worker_haptics: false,
        delivery_check: false,
        wakelock: false from exact_core_plan::wakelock_required(plan),
        orientationlock: false,
        field_decorations: false,
        clipboard_writer: false from exact_core_plan::clipboard_writer_required(plan),
        bar_menus: false,
        leading_titles: false,
        shortcut_rows: false,
        button_hints: false,
        invokers: true,
        interest: true [input] from selection::native_property(plan, &[PropId::Interestfor]),
        arrangement: false,
        hatches: false,
        key_routes: false,
        press_detail: false,
        file_picker: false,
        file_cancel: false,
        slider_text: false,
        bound_path: true derived(base.vectors && (0..plan.nodes.len() as u32)
            .any(|i| exact_vector::lower::has_bound_path(plan, i))),
        date_picker: true derived(base.day_picker || base.time_picker),
        select_control: true from exact_core_link::plan_uses_select(plan),
        live_options: false,
        switch_control: false,
        grouped_rows: false,
        section_reorder: false,
        localized: false from plan.locale.is_some(),
        wall_clock: true from plan.locale.is_some() || selection::reads_wall_clock(plan),
        bundle_version: false from exact_core_plan::host_facts::reads_bundle_version(plan),
        button_metrics: false,
        sheet_return: false,
        modal_blur: false,
        root_settings: false from plan.root_settings_required(),
        watch_state: false,
        shared_settings: false derived(base.multi_window && base.archive_plan.root_settings),
        timer_delays: true from plan.has_timer_delays(),
    }
    swift(plan, config, release, local_views, app_modules) deriving_from base {
        worker_engine: false,
        typography: true => "macosHasTypography" from selection::typography(plan)
            || exact_core_link::plan_uses_font_typography(plan),
        text_box: true from has_style(plan, StyleId::TextBoxTrim),
        custom_fonts: true [standard_library] from exact_core_link::plan_uses_custom_fonts(plan),
        font_families: true derived(base.custom_fonts || base.archive_plan.markdown_runs
            || has_style(plan, StyleId::FontFamily)),
        native_hints: true,
        native_events: true,
        scene_admission: true [hint] => "macosHasSceneAdmission" from selection::native(plan, "Head")
            || selection::landmarks(plan)
            || selection::colour_scopes(plan)
            || exact_core_link::plan_uses_set_scheme(plan),
        caret_color: true derived(base.field && has_style(plan, StyleId::CaretColor)),
        appearance: true from selection::appearance(plan),
        visual_effects: true [hint] => "macosHasVisualEffects" from selection::visual_effects(plan),
        swipe_actions: true [hint] from presentation::has_swipe_groups(plan),
        snap: true [hint] => "macosHasSnap" from selection::snap(plan),
        scroll_indicators: true => "macosHasScrollIndicators" from selection::scroll_indicators(plan),
        scroll_policy: true [hint] from selection::native_property(plan, &exact_schema::safe_area::SCROLL_PROPERTIES),
        refresh: true [input] from exact_core_link::plan_uses_refresh(plan),
        scroll_positions: true from selection::native_property(plan, &[PropId::ScrollLeft, PropId::ScrollTop]),
        scroll_geometry: true [hint] from selection::geometry_scroll(plan),
        scroll: true => "macosHasScroll" from selection::native(plan, "Scroll"),
        virtual_lists: true derived(base.scroll && exact_core_plan::lists::uses_window(plan)),
        pinned_headers: true derived(base.scroll && selection::pinned_headers(plan)),
        grouped_rows: true from presentation::has_grouped_rows(plan),
        viewport: true [hint],
        system_scheme: true from selection::reads_resource(plan, "exactViewport", &["prefersColorScheme"]),
        window_content_insets: true,
        screen_insets: true,
        native_chain: true from selection::native_chain(plan),
        auxiliary_areas: true from exact_core_plan::geometry_auxiliary(plan),
        opening_cover: false,
        window_page: true from plan.has_live_sources() || plan.resources.iter()
            .any(|row| exact_core_plan::host_facts::reads_window(plan, row, None)),
        window_name: true from selection::reads_resource(plan, exact_plan::page::SOURCE, &["name"]),
        keep_running: true from config.window.keep_running,
        accessory: true from config.accessory,
        image_data: true,
        image_edges: true from selection::native_property(plan, &[PropId::SafeAreaExtend]),
        symbol_paint: true from has_style(plan, StyleId::SymbolRendering),
        field: true from selection::native(plan, "Field"),
        // The engine's submit site is part of the native input layer.
        field_submit: true [hint] derived(base.field && selection::field_submit(plan)),
        recipient_fields: true from node_has(plan, NodeType::TextInput, PropId::Multiple),
        markdown_editor: true [hint, standard_library] from selection::markdown_editor(plan),
        textarea: true from selection::textarea(plan),
        editor_padding: true [hint] derived(base.textarea && selection::inset_readers::inset_readers(plan).scroll_credit),
        growing_textarea: true [hint] from selection::growing_textarea(plan),
        form_controls: true [shown] from plan_uses_form_controls(plan),
        day_picker: true from selection::native(plan, "Date"),
        time_picker: true from selection::native(plan, "Time"),
        tab_strips: true from plan_uses_segments(plan, "tablist", "tab", AccessibilitySelected),
        radio_strips: true from plan_uses_segments(plan, "radiogroup", "radio", AccessibilityChecked),
        choice_states: true from selection::native_property(plan, &[
            AccessibilityChecked, AccessibilityPressed, AccessibilitySelected,
        ]),
        vectors: true from selection::native(plan, "Svg"),
        template_icons: true from exact_apple_stamp::vectors::has_templates(plan),
        vector_metrics: true derived(base.vectors && exact_core_plan::native_tables::bound_vector_metrics(plan)),
        transport: true from !plan.fetches.is_empty(),
        clock: true from selection::clock(plan),
        frame_timers: true from plan.timers.iter().any(|t| t.frame),
        heading: true => "macosHasHeading" from plan.bindings.iter().any(|b| {
            b.is_prop(PropId::AccessibilityRole)
                && b.direct_text(plan).is_none_or(|r| r == exact_scene::Role::Heading.name())
        }),
        test_identifiers: true [standard_library] => "macosHasTestIdentifiers" from selection::test_identifiers(plan),
        router: true => "macosHasRouter" from plan.router.is_some(),
        route_sheets: true derived(base.router && selection::route_sheets(plan)),
        route_inspectors: false [hint] from !plan.route_inspectors.is_empty(),
        menus: true [hint] derived(base.shortcuts || selection::native_property(plan,
            &[PropId::MenuPlacement, PropId::MenuRemove, PropId::MenuKeys])),
        dock: true,
        status_items: true,
        tooltips: true [hint] from selection::native_property(plan, &[PropId::Title]),
        tab_indices: true [hint] from selection::native_property(plan, &[PropId::TabIndex]),
        return_presses: true [hint] from selection::native_property(plan, &[PropId::ReturnPresses]),
        retain_focus: true [hint] from selection::native_property(plan, &[PropId::RetainFocus]),
        dialogs: true [shown] => "macosHasDialogs",
        prompt_fields: true,
        alert_checkboxes: true,
        dialog_commands: true from exact_core_link::dialog_commands_required(plan),
        dialog_sheets: true,
        toggle_events: true => "macosHasToggleEvents" from handles(plan, &[Toggle]),
        shortcuts: true from selection::native_property(plan, &[PropId::AccessibilityKeyShortcuts]),
        menu_shortcuts: true,
        opening_keys: false,
        ordered_keys: false => "macOrderedKeys",
        prepare_editor: false,
        select_text: true,
        field_selection: true,
        document_selection: true,
        range_frame: true from exact_core_plan::uses_range_frame(plan),
        replace_text: true,
        context_menus: true [shown],
        menu_titles: true from !crate::menu_titles::for_language(&config.lang).is_empty(),
        protocol_handlers: true,
        multi_window: true [standard_library] => "macosHasMultiWindow" from exact_core_link::plan_uses_open_window(plan)
            || !plan.route_windows.is_empty()
            || plan_uses_window_links(plan),
        host_commands: true [hint, standard_library] derived(base.reveal || base.share || base.open_url
            || base.archive_plan.mac_text_export || exact_core_link::plan_uses_host_commands(plan)),
        share: true from exact_core_plan::any_command(plan, |name, _| name == "share"),
        open_url: true from exact_core_plan::open_url_required(plan),
        reveal: true from exact_core_link::plan_uses_element_scroll(plan),
        window_commands: true from exact_core_link::plan_uses_window_commands(plan),
        page_zoom: true from uses_page_zoom(plan),
        nav_chrome: true [hint] => "macosHasNavChrome" from selection::navigation_chrome(plan),
        navigation_scroll: true,
        hidden_bars: true from selection::hidden_bars(plan),
        header_subtitle: true from selection::header_subtitle(plan),
        search_controls: true [hint] from selection::search_controls(plan),
        header_search: true derived(base.nav_chrome && base.field && selection::header_search(plan)),
        first_click: true from plan.bindings.iter()
            .any(|b| b.is_prop(PropId::Href) && b.direct_text(plan) != Some(""))
            || ["Button", "Pressable"].iter().any(|kind| selection::native(plan, kind))
            || exact_core_plan::native_tables::listeners(plan, Press)
                .any(|(_, node)| [NodeType::View as u8, NodeType::Text as u8].contains(&node.node_type)),
        hrefs: true [shown] => "macosHasHrefs" from selection::hrefs(plan),
        drag_links: true from selection::drag_links(plan),
        local_drops: true from selection::local_drops(plan),
        spring_links: true from selection::native_property(plan, &[PropId::Springload]),
        material: true [hint] => "macosHasMaterial" from exact_core_link::plan_uses_material(plan)
            || exact_core_link::plan_uses_glass_button(plan),
        button_face: true [hint] from exact_core_link::plan_uses_button_face(plan),
        button_accent: true derived(base.button_face && uses_accent_button(plan)),
        box_shadow: true [hint] from exact_core_link::plan_uses_box_shadow(plan),
        gradient: true from exact_core_link::plan_uses_gradient(plan),
        text_selection: true from exact_core_plan::uses_text_selection(plan),
        paragraph_links: true derived(base.archive_plan.markdown_runs && presentation::uses_paragraph_links(plan)),
        inline_paragraphs: true derived(base.archive_plan.markdown_runs || selection::inline_paragraphs(plan)),
        transform: true [hint],
        fades: true [hint] from exact_core_link::plan_uses_animations(plan),
        scale_keyframes: true => "macScaleKeyframes" derived(base.fades && exact_core_link::appkit_scale_keyframes(plan)),
        transitions: true,
        layout_transitions: true,
        hover: true [input] from handles(plan, &[Hover]),
        pointer: true [input],
        wheel: true from handles(plan, &[Wheel]),
        history_swipe: true from handles(plan, &[Historyswipe]),
        mouse_press: true [input] => "macMouseValues" derived(base.archive_plan.list_selection || plan.takes_mouse_record()),
        focus_events: true => "macFocusEvents" from handles(plan, &[Focusin, Focusout]),
        field_keys: true [input] derived(base.key_capture || base.focus_events || handles(plan, &[Key, Focus, Blur])),
        editor_keys: true,
        key_capture: true from handles(plan, &[Keycapture]),
        focus_ring_override: true [hint] from config.store || exact_core_plan::uses_focus_ring_override(plan),
        video: true [hint] from exact_core_link::plan_uses_video(plan),
        video_controls: false derived(base.video && exact_core_link::plan_uses_video_controls(plan)),
        webview: false [hint, standard_library] from crate::reader::selected(plan),
        prewarm_reader: false derived(base.webview && config.prewarm_reader),
        native_views: false [shown] from local_views || exact_core_link::plan_uses_native_views(plan),
        worlds: false,
        origin: false => "macosUsesOrigin",
        workspace: true from config.workspace.is_some(),
        workspace_activation: false [shown],
        styled_measure: true,
        tier2: false from selection::needs_tier2_text(plan),
    }
}

impl SelectedPlan {
    pub(crate) fn core_links(
        &mut self,
        plan: &Plan,
        development: bool,
    ) -> Result<String, crate::MacosAdmissionRefusal> {
        if let Some(links) = self.release_links.take() {
            return links;
        }
        let mut gaps = Default::default();
        self.archive_plan
            .emit_links(
                plan,
                self.tier2,
                self.native_hints.then_some(self.scene_admission),
                development,
                &mut gaps,
            )
            .map_err(|raw| crate::admit::link_refusal(raw, gaps))
    }

    pub(crate) fn mac_prefix(&self) -> &'static str {
        if self.worker_engine {
            "exact_worker_"
        } else {
            "exact_mac_"
        }
    }

    pub(crate) fn session_prefix(&self) -> &'static str {
        CapturedInputs::session_prefix(self.captured, self.worker_engine)
    }

    pub(crate) fn has_window_registry(&self) -> bool {
        self.nav_chrome || self.material || self.router || self.multi_window || self.workspace
    }

    pub(crate) fn has_menu_host(&self) -> bool {
        self.dialogs || self.menus || self.shortcuts || self.context_menus
    }

    pub(crate) fn collects_menu_rows(&self) -> bool {
        self.native_hints && (self.context_menus || (self.status_items && self.dialogs))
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

/// Swift target triple for `xcrun --sdk macosx swiftc`.
pub fn swift_target_triple(minimum_os: &str) -> String {
    let arch = cfg!(target_arch = "x86_64")
        .then_some("x86_64")
        .unwrap_or("arm64");
    format!("{arch}-apple-macos{minimum_os}")
}

/// Select the single staticlib archive, scene catalogue, and Swift feature flags for `plan`.
pub fn select_for_plan(plan: &Plan, config: &MacosAppConfig, release: bool) -> SelectedPlan {
    use exact_apple_tool::build::native_views::local;
    select_with_modules(
        plan,
        config,
        release,
        local::has_views(plan),
        local::has_calls(plan),
    )
}

pub(crate) fn uses_page_zoom(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, _| name == exact_core_plan::PAGE_ZOOM_COMMAND)
}

fn handles(plan: &Plan, events: &[EventKind]) -> bool {
    plan.handlers.iter().any(|h| events.contains(&h.event))
}

fn has_style(plan: &Plan, id: StyleId) -> bool {
    plan.bindings.iter().any(|b| b.is_style(id))
}

fn uses_accent_button(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ButtonStyle))
        .any(|b| {
            let mut accent = false;
            let closed = exact_core_plan::closed_words(plan, &b, |name| {
                accent |= exact_schema::button_style(name)
                    .is_some_and(|style| style.macos.trim_start_matches('~') == "push-accent");
            });
            accent || !closed
        })
}

pub(crate) fn select_with_modules(
    plan: &Plan,
    config: &MacosAppConfig,
    release: bool,
    local_views: bool,
    app_modules: bool,
) -> SelectedPlan {
    let mut s = SelectedPlan::from_plan(plan, config, release, local_views, app_modules);
    let images = s.archive_plan.images;
    let has_prop = |prop| selection::native_property(plan, &[prop]);
    let context_popover = has_prop(PropId::ContextPopover);
    use exact_plan::EventKind::*;
    s.context_menus = context_popover || handles(plan, &[Contextmenu]);
    s.dialogs = selection::alerts(plan)
        || s.dialog_commands
        || s.toggle_events
        || context_popover
        || s.archive_plan.interest;
    s.dialog_sheets = s.dialogs && selection::dialog_sheet(plan);
    s.prompt_fields = s.dialogs && s.field && selection::prompt_fields(plan);
    s.alert_checkboxes = s.dialogs && s.form_controls && exact_core_plan::alert_checkboxes(plan);
    (s.layout_transitions, s.transitions, s.transform) = selection::appkit::motion(plan);
    s.native_chain |= s.auxiliary_areas;
    (s.window_content_insets, s.screen_insets) = if s.auxiliary_areas {
        (true, true)
    } else {
        selection::appkit_window_insets(plan)
    };
    s.viewport = s.page_zoom
        || s.system_scheme
        || s.window_content_insets
        || s.screen_insets
        || selection::appkit_viewport(plan);
    let reorder = s.virtual_lists && selection::appkit::single_list_reorder(plan);
    s.pointer = reorder
        || s.wheel
        || s.history_swipe
        || handles(plan, &[Pan, Pointerdown, Pointermove, Pointerup])
        || has_style(plan, StyleId::Cursor);
    s.image_events = exact_apple_tool::build::ImageEvents::select(plan, images, false);
    let command = |wanted: &str| exact_core_plan::any_command(plan, |name, _| name == wanted);
    let listens = |kind: NodeType| {
        exact_core_plan::native_tables::listeners(plan, Selectionchange)
            .any(|(_, node)| node.node_type == kind as u8)
    };
    s.replace_text = s.field && command("setRangeText");
    s.field_selection = s.field
        && (s.range_frame
            || command("setSelectionRange")
            || listens(NodeType::TextInput)
            || (s.replace_text && plan.takes_event_record(Input, 1)));
    s.document_selection = s.text_selection
        && (s.range_frame || command("removeAllRanges") || listens(NodeType::Text));
    let selection_input = s.field_selection || s.document_selection;
    s.workspace_columns = config.workspace_columns(plan).unwrap_or_default();
    s.archive_plan.mac_table = !s.workspace_columns.is_empty();
    s.workspace_activation = s.archive_plan.mac_table && handles(plan, &[Dblclick]);
    let needs = s.requirements();
    let shown = selection_input || needs.shown || needs.input;
    s.native_events = shown;
    s.native_hints = shown
        || needs.hint
        || has_prop(PropId::NavigationHistory)
        || s.image_events.any()
        || selection::shared_native_hints(plan)
        || node_has(plan, NodeType::TextInput, PropId::Type);
    // The minimal engine leaves the header in the page.
    s.header_subtitle &= s.native_hints;

    s.captured =
        CapturedInputs::for_plan(plan, s.clock || s.dialog_commands, s.scroll, false, shown);
    let piece = match s.captured {
        Some(c) if c.clock || s.scroll || needs.input || s.dialog_commands => "inputs",
        Some(_) => "shown",
        None if s.transport => "transport",
        None => "session",
    };
    let catalogue = scene_catalogue(
        s.vectors,
        s.scene_admission,
        s.native_hints,
        s.typography,
        images,
    );

    s.archive_plan = CoreArchivePlan {
        target: macos_target_triple().to_owned(),
        deployment_target: Some(config.minimum_os.clone()),
        catalogue,
        piece: piece.to_owned(),
        gestures: reorder,
        selection_events: selection_input,
        host_requires_std: selection_input || needs.standard_library,
        mac_store: config.store.then(|| "store.rs".into()),
        mac_store_sources: if config.store && config.store_sources.is_empty() {
            exact_core_plan::app_sources(plan)
        } else {
            config.store_sources.clone()
        },
        ..s.archive_plan
    };

    // Only a candidate for the minimal archive needs its engine links before
    // Swift selects the session constructor. Keep them for the archive build.
    if s.archive_plan.uses_no_std() {
        s.release_links = Some(s.core_links(plan, false));
    }
    s.no_std = s.archive_plan.uses_no_std();
    // Every selected entry must accept a WorkerSession. Companions with
    // direct engine access stay on the ordinary captured session.
    s.worker_engine = config.worker_engine
        && release
        && s.scroll
        && !s.no_std
        && (s.virtual_lists || config.workspace.is_some());
    let keys = exact_core_plan::native_tables::key_listeners(plan);
    let keyboard = s.key_capture || s.shortcuts || keys.any;
    s.editor_keys = s.field && s.key_capture || keys.editor;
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
            || s.editor_keys
            || (s.shortcuts && (s.field || keys.any))
            || keys.multiple
            || (s.host_commands
                && exact_core_plan::any_command(plan, |name, _| {
                    matches!(name, "focus" | "blur" | "setRangeText")
                })));
    s.archive_plan.mac_replacements = s.worker_engine && s.replace_text;
    s.archive_plan.mac_reader = s.worker_engine && s.webview;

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
    s.status_items = s.menus && plan_uses_menu_placement(plan, "status");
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
        && ((s.nav_chrome && selection::header_shortcuts(plan))
            || plan.bindings.iter().any(|b| {
                b.is_prop(PropId::AccessibilityKeyShortcuts)
                    && b.direct_text(plan).is_none_or(command_arrow)
            }));
    s.styled_measure = !s.no_std;
    s
}
