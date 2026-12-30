//! Static admission and hostless boot of a validated format-7 plan.
//! A use is one row, one instruction per referring row, or one active feature.
//! Pools count strings or bytes. A positive mapping can have a separate value
//! or ownership restriction, so a partially supported binding is never lost.
#![cfg_attr(exact_core_no_std, no_std)]
extern crate alloc;

const _: () =
    assert!(exact_core::layout_seam::MAX_LAYOUT_DEPTH as usize == exact_plan::MAX_SITE_DEPTH);

// The tests compile the shared style parser with its usual crate path.
#[cfg(test)]
extern crate self as exact_core_plan;
#[doc(hidden)]
pub mod vocab;
use alloc::{format, string::String, vec, vec::Vec};
mod catalog;
/// Identifiers belong to the package. The plan reader must also build without std.
#[path = "../../../modules/packages/clipboard/src/identity.rs"]
pub mod clipboard_identity;
pub mod native_tables;
#[cfg(not(exact_core_no_std))]
pub mod presentation;
pub mod remote;
#[cfg(not(exact_core_no_std))]
pub mod stream;
pub mod swipes;
/// Whether the selected scene catalogue publishes image nodes.
pub use catalog::IMAGE_NODES;
pub use catalog::{AdmissionHost, NOTIFICATIONS_PACKAGE};
pub mod backdrops;
pub mod baked;
pub mod page_motion;
pub mod slider_parts;
pub use code::{
    admit_clipboard, builtin_clipboard_command, clipboard_command, clipboard_module,
    clipboard_writer_required, copy_image_required, deferred_evaluation_order,
    derive_evaluation_order, native_action_entries, resource_evaluation_order,
    text_export_required, wheel_consumption, ClipboardSite, COPY_IMAGE,
};
mod code;
#[cfg(any(not(exact_core_product), exact_host_appkit, exact_key_routes))]
pub use code::bubbling_keys;
#[cfg(not(exact_core_no_std))]
pub use code::declares_text_export;
pub use code::{
    active_press_cue, binding_closed_values, binding_closed_values_with, binding_literal_value,
    closed_string_words, closed_values, closed_words, display_toggles, external_slot,
    fixed_template, has_press_action, literal_numbers, literal_values, optional_displays,
    plain_list_border, result_has, result_literals, written_results,
};
mod computed;
pub mod paint;
mod paint_field;
pub use computed::{
    bind_border, bind_guarded_border, bind_guarded_style, bind_painted_style, bind_scalar_style,
    bind_selected_style, bind_style, colour_text, display_forms, flex_columns, forms, guard_calls,
    guarded_forms, inherits_family, literal_value, math_px, may_return_unit, needs_guard_calls,
    open_line_height, open_style_supported, parse_scalar_open, parse_scalar_open_with,
    parse_scalar_open_with_numbers, solvers, themed_line_height, BoundStyle, Declaration, GridLink,
    LineHeights, Mounted, StyleLink, StyleUnit, StyleWrite, SCALAR_STYLES,
};
pub use exact_core::style_ir::{Direction, StyleValue};
pub use exact_core_data::{
    Capability as WorkCapability, Due, Events as WorkEvents, Failure as WorkFailure,
    Issued as IssuedCall, IssuedHttp, Picture, Target as WorkTarget, TicketState, VisitLookup,
};
pub use exact_core_eval::{untyped, ReadSite, Trap};
#[cfg(not(exact_core_no_std))]
pub use paint::{named_animations, parse_keyframe_animation};
#[cfg(exact_dials)]
pub mod dials;
mod field;
pub mod icons;
#[cfg(exact_theme_modes)]
pub mod modes;
pub use field::style_refusal;
pub mod live_time;
mod panels;
pub use panels::{native_bar, tabs};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextMethod {
    Select,
    SelectionRange,
    RangeText,
    Format,
}

pub fn text_method(name: &str) -> Option<TextMethod> {
    match name {
        "selectText" => Some(TextMethod::Select),
        "setSelectionRange" => Some(TextMethod::SelectionRange),
        "setRangeText" => Some(TextMethod::RangeText),
        "format" => Some(TextMethod::Format),
        _ => None,
    }
}

/// AppKit reports a full-width, zero-height title bar in the window display word.
/// This geometry bit is outside the display preferences mask.
pub const NO_WINDOW_BUTTONS: u32 = 1 << 31;

pub const MAC_WINDOW_CONTROLS: [&str; 3] = [
    "setWindowOpacity",
    "setWindowAlwaysOnTop",
    "setWindowIgnoreMouseEvents",
];

/// Commands whose host is an AppKit window. Bare focus is shared with other hosts.
pub fn appkit_command(name: &str) -> bool {
    MAC_WINDOW_CONTROLS.contains(&name)
        || matches!(
            name,
            "hideWindow" | "exitFullscreen" | "requestFullscreen.window" | PAGE_ZOOM_COMMAND
        )
}

#[cfg(not(exact_core_no_std))]
mod queries;

// An Android build without this link carries no player that can report.
const AUDIO_REPORTS: bool = cfg!(any(
    exact_audio_reports,
    not(any(exact_core_product, target_os = "android"))
));
const VIDEO_PICTURE: bool = cfg!(any(
    exact_video_picture,
    not(any(exact_core_product, target_os = "android"))
));
/// Whether this product can draw the system's colour well, as UIKit, AppKit and GTK do.
pub const COLOR_WELLS: bool = cfg!(any(
    feature = "color-wells",
    all(
        exact_native,
        not(target_os = "linux"),
        any(
            exact_color_input,
            not(any(exact_core_product, exact_android_canvas))
        )
    )
));
/// Whether a reveal can run an action with its result (LLP 1070.000 §1).
const REVEAL_RESULTS: bool = cfg!(any(not(exact_core_product), exact_reveal_results));
/// Whether a row can say that its swipe actions opened or closed (LLP 1263.004 D14).
pub const SWIPE_TOGGLES: bool = cfg!(any(not(exact_core_product), exact_swipe_toggles));
/// Whether this build sends the fields of an event record that only some apps read.
pub const EVENT_FACTS: bool = cfg!(any(not(exact_core_product), exact_event_facts));
/// Whether an app's own Rust can draw a canvas here (LLP 1009). Such a canvas can fail.
pub const SURFACES: bool = cfg!(any(
    not(exact_core_product),
    exact_apple_world,
    exact_android_surfaces
));
/// Whether a field gives an action its range and takes it back (LLP 1258.001 D3.2).
const TEXT_RANGES: bool = cfg!(any(not(exact_core_product), exact_text_ranges));
/// Whether an action can ask which elements are under a point.
pub const POINT_READS: bool = cfg!(any(not(exact_core_product), exact_point_reads));
/// Whether an action can ask where a scroller is.
pub const SCROLL_METRICS: bool = cfg!(any(not(exact_core_product), exact_scroll_metrics));
/// Whether an action can ask the host where a field draws a range of its text.
pub const RANGE_FRAMES: bool = cfg!(any(not(exact_core_product), exact_range_frames));
/// Whether this build can remove a kept value.
const FORGETS: bool = cfg!(all(
    not(exact_core_no_std),
    any(not(exact_core_product), exact_forget)
));
const MAC_TEXT_EXPORT: bool = cfg!(any(not(exact_core_product), exact_mac_text_export));

/// The hybrid builder selects the same bridge for the emitter and the Android library. It opens
/// URLs and the share sheet.
pub const ANDROID_URL_BRIDGE: bool = cfg!(exact_android_open_url);
/// Whether a field can report `paste`. An update cannot bring the handler to an app without it.
pub const PASTES: bool = cfg!(any(
    not(exact_core_product),
    exact_core_dynamic,
    exact_paste
));
/// Whether a fixed product can validate sheets and publish dialog rows.
pub const DIALOG_ROWS: bool = cfg!(exact_dialog_rows);
/// Whether the host tells the hours that a person chose.
pub const FORMAT_HOURS: bool = cfg!(exact_format_hours);
/// Whether the host tells the first day of the week that a person chose.
pub const FIRST_DAY: bool = cfg!(exact_first_day);
#[cfg(not(exact_core_no_std))]
pub use queries::{
    any_command, app_source_names, app_sources, back_guards_required, binds_dialog, calls_command,
    closes_bound_dialog, delivery_check_key, dialog_commands_required,
    direct_dialog_commands_required, document_command, document_commands_required, frame_command,
    frame_partition, frame_veto, haptic_commands_required, has_app_sources, has_focus_stops,
    hears_paste, list_seek_required, lossless_changes, lossless_stream, modal_back_required,
    music_without_host, needs_dialogs, never_wakes, open_url_required, opens_find,
    paste_html_required, paste_items_required, reads_points, root_font_command_required,
    route_sheets, routes_keys, secret_header_names, share_html_required, share_preview_required,
    share_required, share_results_required, shares_stream, shares_streams, show_file_required,
    shows_time, sounds_required, surface_resource_reads, uses_activities, uses_canvas_capture,
    uses_media_seek, uses_motion_results, uses_motion_transaction, uses_range_frame,
    uses_scroll_metrics, uses_show_picker, workspace_save, FRAME_EVENTS,
};
mod button_subtitles;
pub use button_subtitles::button_subtitles;
#[cfg(any(not(exact_core_product), exact_inset_clip, exact_vector_clips))]
pub mod inset;
mod kinds;
mod mounts;
mod regions;
mod runs;
mod sites;
mod state;
pub use exact_core::layout_seam::{
    measured_button_size, read_border, CHECKBOX_FACE, SELECT_FACE, SELECT_RTL_FACE,
};
pub use exact_core::style_ir::named::NAMED_STYLES;
pub use exact_core_regions::mounted::EventError;
pub use kinds::{kinds, native_controls, plan_uses_inline_controls, plan_uses_text_control};
pub use mounts::{ancestor_nodes, leaf_test, ComponentCache, Mounts};
pub use runs::{any_run, inline_pills, pads_runs, run_binds, run_images, symbol_runs};
pub use sites::{
    alert_checkboxes, alert_icon, bound_overflow, bound_overflows, button_box, canvas_keyboard,
    clock_minutes, cuts_middle, disclosures, display_corner_test, enclosing_row, file_drop_filter,
    file_input, file_inputs, follows_box_test, gaps_lines, handles, hosts_spinbutton,
    is_own_spinbutton, key_surfaces, keyboard_dismissal, load_sizes, markdown_field, mount_parents,
    names_shortcut, needs_checkbox, needs_clips, needs_date_picker, needs_popup, needs_slider_text,
    needs_switch, needs_time_picker, needs_toggle, node_bindings, own_spinbutton, permanent_title,
    pinches, plain_line, plan_reads_orientation, pointer_events, popup_button, pressed_look,
    pressed_row, pressed_rows, range_input, range_inputs, reads_orientation, reads_pointers,
    relative_paths, scales_font, scroll_drags, selection_events, shrinking_titles,
    shrinks_one_line, sizing_titles, snap_changes, takes_load_size, text_fields, unkept_date_step,
    uses_display_corner, vertical_input, BindingKey, Site, DATE_STEP_REASON, DATE_STEP_REPAIR,
};
pub use sites::{
    button, button_metrics_eligible_nodes, button_size, button_size_binding, button_sizes,
    button_symbol, computes_translate, implicit_control_size, measured_button_style,
    needs_button_face, needs_button_metrics, needs_system_spacing, writes_system_spacing,
};
pub use sites::{
    color_alpha, needs_color_well, needs_file_picker, needs_slider, needs_stepper, pushes_select,
};
pub use sites::{editor_sizing, literal_text};
pub mod visibility;

pub use computed::math_px_sum;
pub use links::chosen_clips;
pub use sites::clip_choice;

pub use exact_scroll_placement::{
    Ack as PlacementAck, Payload as PlacementPayload, Request as PlacementRequest,
};
#[cfg(not(exact_core_no_std))]
pub use state::hooks::{
    geometry_record, ActionHook, CanonicalPlanOptions, Geometry, RangeReader, RootSettings,
};
#[cfg(exact_host_appkit)]
pub use state::HistoryStep;
#[cfg(not(exact_core_no_std))]
pub use state::LayoutReads;
#[cfg(any(not(exact_core_product), exact_swipe_toggles))]
pub use state::OpenSwipe;
pub use state::{
    boot_linked, boot_product, boot_selected, direct, geometry_auxiliary, geometry_bar,
    geometry_bar_guide, geometry_chrome, geometry_hierarchy, geometry_insets, geometry_keyboard,
    geometry_keyboard_guide, geometry_keyboard_tracking, geometry_scroll_phase,
    geometry_size_classes, geometry_tab_accessory, geometry_tab_presentation, geometry_view,
    is_carryable_root_slot, mouse_record, needs_session, plain_text_root, reads_resource,
    types_compatible, ActionError, Admitted, CarryReport, GeometryInsets, ListName, NativeBand,
    NativeReport, NativeSnapshot, OwnerBlock, ReservedRegion, Session, TabGuardVerdict,
    TerminalCarry, ViewSample, WindowFeedback, MAX_CLOCK,
};
pub use state::{with_facts, CAPS_LOCK, NUM_LOCK, PLACEMENT_PIXEL, PLACES};
#[cfg(not(exact_core_product))]
pub use state::{DevelopmentLaunch, OwnedState, RowKeys};

/// Internal command carrying the dialog that follows a committed blur.
#[cfg(any(exact_modal_blur, not(exact_core_product)))]
pub const BLUR_BEFORE_MODAL: &str = "blurBeforeModal";
pub use vocab::Column as StyleColumn;

/// The iOS column needs literal colours even when the build host can carry roles.
pub const fn supports_colour_roles(column: Option<StyleColumn>) -> bool {
    cfg!(not(any(target_os = "ios", exact_no_scene_colours)))
        && !matches!(column, Some(StyleColumn::Ios))
}

/// Contract `InputEvent` in field order with UTF-16 offsets.
pub fn input_record(
    value: &Value,
    checked: bool,
    [start, end]: [usize; 2],
    direction: &str,
    kind: &str,
    data: Option<&str>,
    composing: bool,
) -> Value {
    Value::record(vec![
        value.clone(),
        Value::Bool(checked),
        Value::Number(start as f64),
        Value::Number(end as f64),
        Value::str(direction),
        Value::str(kind),
        data.map_or(Value::NONE, |s| Value::some(Value::str(s))),
        Value::Bool(false),
        Value::Bool(composing),
    ])
}

/// Validate a geometry declaration and project it before a native view is mounted.
pub fn unmounted_geometry(
    plan: &exact_plan::Plan,
    row: &exact_plan::ResourcesRow,
) -> Option<exact_plan::Value> {
    use state::geometry;
    if !matches!(plan.str(row.source), "exactGeometry" | "exactNativeChain") {
        return None;
    }
    geometry::checked(plan, row, Some(geometry::project))
}

pub use state::geometry::{geometry_scroll, visible_keys_mismatch, visible_rows};

/// Maximum number of due items a single clock advance may fire.
pub const TIMER_FIRE_LIMIT: usize = 4096;

/// A mounted list's logical row count and end tolerance, shared by direct and worker
/// presentation. Its placement reaches a host as scene requests (LLP 1172.002.001).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListRows {
    pub count: usize,
    /// Exclusive distance from the native end within which a reader follows it. Zero for
    /// a list that does not follow its end.
    pub end_slack: f64,
}

mod atoms;
#[cfg(not(exact_core_product))]
pub mod authored;
mod columns;
mod links;
pub use atoms::{AtomLength, AtomLink, AtomPaint, AtomRoom};
pub use columns::{carried_kind, needs_columns, ColumnLink, ColumnState, COLUMNS};
#[cfg(exact_live_reads)]
pub use exact_core_data::feeds::{Heard, Hearing};
pub use exact_core_data::host_facts;
pub use exact_core_data::kept;
pub use exact_core_data::terminal_surface;
pub use exact_core_data::viewport as viewport_data;
pub use links::{
    bound_clips, keyed_regions_with, needs_layout, regions_with, BodyLink, ClipUnit, IntoPlan,
    KeptLinks, LaunchRoute, PlanInput, PlanRef, Product, RegionOccurrence, RegionOccurrences,
    RegionRender, RegionShape, Repeated, RootLists, RouteLinks, RouterCheck, RunLink, SourceLinks,
    ThemeLink, BORDERS, BOUND_STYLE, CALL_SENDS, CARRIED, CLIPBOARD_WRITER, CLIPS, COMPONENTS,
    CONTROLS, DECODE_COMPONENTS, DISPLAY_TOGGLE, DYNAMIC_SOURCES, GUARD_CALLS, HIDDEN_TEXT,
    HOST_COMMANDS, HTTP_SENDS, IMAGES, IMAGE_ERRORS, KEYED_REGIONS, LAUNCH_ROOTED, LISTS,
    MOUNTED_STYLE, MUTATION_OWNERS, NATIVE_BAR, OPTIONAL_DISPLAY, ORIENTATIONLOCK, PAGINATED,
    PAINT_ORDER, POSITION_CHOICES, PROPERTY_WORDS, READS, REGIONS, ROOT_FONT, ROUTES, SCHEDULED,
    SCHEDULED_HTTP_SENDS, SCROLL_ACTIONS, SOURCES, STATEFUL, STYLED, STYLE_MASK, TABS, TEXT_ROOT,
    THEME, TIMERS, UNREAD_ROWS, VIEWPORT_MINIMA, WAKELOCK, WINDOWS,
};
pub(crate) use links::{forest, held};
pub use regions::{
    option_groups, option_lines, paragraph_regions, refreshes_leaves, select_mounts,
    DescriptionMargins, RegionLinks, RegionTree,
};
pub use theme::{
    colour_with as theme_colour_with, css_colours as theme_css_colours,
    fixed_literal as theme_fixed_literal, fixed_number as theme_fixed_number,
    fixed_scalar as theme_fixed_scalar, fixed_value as theme_fixed_value, generic_font_stack,
    linked_colour as theme_linked_colour, paint_value as theme_paint_value, scheme_colour,
    surface_colour, surface_colour_value, takes_number as theme_takes_number, SurfaceColour,
    FULL_THEME,
};
mod theme;
use columns::rule_of;

/// Keep admission and execution together when a host replaces an evaluator.
/// Dynamic readers admit by opcode and call in the census instead.
#[derive(Clone, Copy)]
pub struct Bodies {
    pub admits: Option<fn(&[u8]) -> bool>,
    pub lower: BodyLink,
}

impl Bodies {
    /// A replacement for a single text node can introduce literal table tags.
    pub const LITERAL_STRINGS: Self = Self {
        admits: Some(|wire| direct(wire, Opcode::Str).is_some()),
        lower: |wire| {
            direct(wire, Opcode::Str).ok_or("expected a literal string")?;
            exact_core_eval::lower_linked(wire, |op, _| match op {
                Opcode::Str => Some(exact_core_eval::op::string),
                Opcode::Return => Some(exact_core_eval::op::finish),
                _ => None,
            })
        },
    };
}

/// The immutable plan's decoder and its matching admission check. Keep the
/// validation entry private so only a PlanView can supply a validated plan.
#[derive(Clone, Copy)]
pub struct Decoder {
    validate: exact_plan::input::Validator,
    tables: exact_plan::input::Tables,
    paged: bool,
    #[cfg(exact_update_kinds)]
    kinds: Option<&'static str>,
}

impl Decoder {
    #[inline]
    pub const fn new(properties: u32, paged: bool) -> Self {
        Self::select(properties, paged, false, false)
    }

    #[inline]
    pub const fn with_failures(properties: u32, paged: bool) -> Self {
        Self::select(properties, paged, true, false)
    }

    #[inline]
    pub const fn with_timer_delays(properties: u32, paged: bool, failures: bool) -> Self {
        Self::select(properties, paged, failures, true)
    }

    #[inline]
    const fn select(properties: u32, paged: bool, failures: bool, timer_delays: bool) -> Self {
        let tables = exact_plan::input::Tables {
            components: properties & DECODE_COMPONENTS != 0,
            paginated: properties & PAGINATED != 0,
            failures,
            timer_delays: timer_delays && !cfg!(exact_literal_timers),
            refusals: false,
            #[cfg(exact_live_reads)]
            lives: false,
            #[cfg(exact_timeouts)]
            timeouts: false,
            #[cfg(exact_field_defaults)]
            field_defaults: false,
            #[cfg(exact_functions)]
            functions: false,
        };
        Self {
            validate: tables.validator(),
            tables,
            paged,
            #[cfg(exact_update_kinds)]
            kinds: None,
        }
    }

    /// Refuse a plan with a kind that is not in `own`, the [`kinds()`] of the release's plan.
    #[cfg(exact_update_kinds)]
    pub const fn with_kinds(mut self, own: &'static str) -> Self {
        self.kinds = Some(own);
        self
    }

    #[inline]
    pub const fn with_field_defaults(self) -> Self {
        #[cfg(exact_field_defaults)]
        {
            let tables = exact_plan::input::Tables {
                field_defaults: true,
                ..self.tables
            };
            Self {
                validate: tables.validator(),
                tables,
                ..self
            }
        }
        #[cfg(not(exact_field_defaults))]
        {
            self
        }
    }

    #[inline]
    pub const fn with_functions(self) -> Self {
        #[cfg(exact_functions)]
        {
            let mut reader = self;
            reader.tables.functions = true;
            reader.validate = reader.tables.validator();
            reader
        }
        #[cfg(not(exact_functions))]
        self
    }

    #[cfg_attr(not(exact_live_reads), allow(unused_mut))]
    #[inline]
    pub const fn with_live_reads(mut self) -> Self {
        #[cfg(exact_live_reads)]
        {
            self.tables.lives = true;
            self.validate = self.tables.validator();
        }
        self
    }

    #[cfg_attr(not(exact_timeouts), allow(unused_mut))]
    #[inline]
    pub const fn with_timeouts(mut self) -> Self {
        #[cfg(exact_timeouts)]
        {
            self.tables.timeouts = true;
            self.validate = self.tables.validator();
        }
        self
    }

    #[inline]
    pub const fn with_refusals(mut self) -> Self {
        self.tables.refusals = true;
        self.validate = self.tables.validator();
        self
    }
}

/// The cell inset and the default controller margin in 1/64 points. Both fit in the
/// space of one layout length. Mounted controllers supply their own margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UIKitRowInsets {
    pub inner: u16,
    pub outer: u16,
}

#[derive(Clone, Copy)]
pub struct Links {
    pub decoder: Decoder,
    pub product: Option<&'static Product>,
    /// Present when the plan declares a native clipboard operation, including an unused action.
    pub clipboard: Option<fn(&Plan, ClipboardSite<'_>, bool, &mut Option<bool>) -> bool>,
    /// The host may name a metric column distinct from its typography column.
    pub style_column: Option<StyleColumn>,
    /// UIKit list defaults sampled before layout starts.
    pub uikit_row_inset: Option<UIKitRowInsets>,
    /// The plan sets a property whose words select layout, publication or secure input, has a
    /// list, a region at a delivered list's places ([`delivers`]) or a row of the admission
    /// table with no unit, makes a call in a guard, toggles display, matches an option, computes position, sets a
    /// native bar, or declares a tab. The bits are [`PROPERTY_WORDS`], [`LISTS`], [`WINDOWS`],
    /// [`DELIVERED`], [`UNREAD_ROWS`], [`GUARD_CALLS`], [`DISPLAY_TOGGLE`], [`OPTIONAL_DISPLAY`],
    /// [`POSITION_CHOICES`], [`NATIVE_BAR`], [`TABS`] and [`HIDDEN_TEXT`].
    pub property_mask: u32,
    pub body: Bodies,
    /// The opcode names admission accepts: the evaluator's own table where admission is
    /// dynamic. A product passes every name and links no table: its bodies are selected
    /// from its own plan's instructions, and an instruction of another plan is in a body
    /// its links do not hold, which is refused whole.
    pub opcodes: fn(&str) -> bool,
    /// The session's layout driver over the solvers of LLP 1186. Only sessions
    /// that mount nodes or regions need one. A document projects its view separately.
    pub layout: Option<exact_core::layout_seam::LayoutDriverFactory>,
    /// Present exactly when the plan needs a session.
    pub run: Option<RunLink>,
    pub styles: Option<&'static StyleUnit>,
    /// Present exactly when the plan has a router.
    pub routes: Option<RouteLinks>,
    /// Present exactly when the plan has a keyed region.
    pub regions: Option<RegionLinks>,
    /// Present exactly when the plan has a scroll view or an overflow declaration.
    pub clips: Option<&'static ClipUnit>,
    /// Present for a resource, declared fetch, or action that sends.
    pub data: Option<&'static SourceLinks>,
    pub fetches: Option<exact_core_data::FetchLink>,
    /// Present exactly when the plan has a theme.
    pub theme: Option<ThemeLink>,
    /// Present exactly when a node carries a property as a column.
    pub columns: Option<&'static ColumnLink>,
    pub native: Option<&'static native_tables::NativeTables>,
}

fn word_binding(b: &exact_plan::BindingsRow, native: bool) -> bool {
    use crate::{sites::BindingKey, vocab::PropId::*};
    button_size_binding(b)
        || b.is_style(vocab::StyleId::PressHaptic)
        || b.is_prop(Type)
        || b.is_prop(SemanticTag)
        || b.is_prop(AccessibilityRole)
        || (native
            && [NavigationBar, AccessibilityActions, AccessibilityDetails]
                .into_iter()
                .any(|prop| b.is_prop(prop)))
        || (!native && (b.is_prop(NavigationDetent) || b.is_prop(NavigationGrabber)))
}

pub fn needs_property_words(p: &Plan) -> bool {
    needs_property_words_for(p, cfg!(exact_native))
}

/// Native archives validate sheet words through their dialog table.
pub fn needs_property_words_for(p: &Plan, native: bool) -> bool {
    p.bindings.iter().any(|b| word_binding(&b, native))
}

/// Whether a header button takes its words from the system.
pub fn button_role(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::ButtonRole)
}

/// Whether an alert asks for the platform's caution symbol.
pub fn critical_alert(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Severity)
}

/// Whether a native button shows the system's spinner.
pub fn button_spinner(plan: &Plan) -> bool {
    let spinner = |s: &str| s.starts_with(exact_schema::BUTTON_SPINNER);
    plan.strings.iter().any(spinner)
}

/// Whether an element asks to be a window's first accessibility target.
pub fn default_focus(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityDefaultFocus)
}

/// Whether the presentation can answer a screen reader's system action.
pub fn accessibility_actions(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityAction)
}

pub fn has_accessibility_action(plan: &Plan, action: exact_schema::AccessibilityAction) -> bool {
    plan.bindings.iter().any(|b| {
        b.is_prop(exact_schema::PropId::AccessibilityAction)
            && native_tables::literal_string(plan, b.expr) == Some(action.name())
    })
}

/// Whether an element names keys that press it.
pub fn key_shortcuts(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityKeyShortcuts)
}

/// Whether a controller needs a system gesture preference.
pub fn gesture_edges(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::DeferredGestureEdges)
}

mod bar_properties;
pub use bar_properties::*;
mod control_properties;
pub use control_properties::*;
mod host_properties;
pub use host_properties::*;
mod text_properties;
pub use text_properties::*;

/// Whether an element asks something of the window itself (LLP 1172.008.001 D4, D5).
pub fn window_requests_required(plan: &Plan) -> bool {
    use crate::vocab::PropId::{Screenbrightness, Screencapture};
    binds_property(plan, Screencapture) || binds_property(plan, Screenbrightness)
}

/// Whether an `image` has a stand-in or fades its picture in.
pub fn image_fade(plan: &Plan) -> bool {
    use crate::vocab::PropId::{FadeDuration, ImagePlaceholder};
    binds_property(plan, ImagePlaceholder) || binds_property(plan, FadeDuration)
}

fn binds_property(plan: &Plan, prop: crate::vocab::PropId) -> bool {
    binds_column(plan, prop as u16)
}

/// Whether a node binds the property with this number.
pub fn binds_column(plan: &Plan, column: u16) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.kind == BindingKind::Prop && b.id == column)
}

/// Screen requests select independent reducers and host readers (LLP 1172.008.001).
pub fn wakelock_required(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Wakelock)
}

pub fn orientationlock_required(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Orientationlock)
}

/// Effective binding keys after the host has selected the looks it plays.
pub fn needs_live_time(has: impl Fn(&str) -> bool) -> bool {
    has("prop.datetime") || has("prop.start")
}

pub fn needs_transitions(has: impl Fn(&str) -> bool) -> bool {
    has("style.transition") || has("style.layout_transition")
}

pub fn sets_root_font(used: &Counts) -> bool {
    used.contains_key(support::ROOT_FONT_KEY)
}

#[inline]
fn url_opener(host: AdmissionHost, apple: bool, preview: bool) -> bool {
    preview || apple || (support::URL_ROWS && host == AdmissionHost::AndroidCanvas)
}

impl Links {
    /// Dynamic hosts and products accepting replacement plans can receive larger pools.
    pub const fn paged_code(&self) -> bool {
        assert!(
            !self.decoder.paged || exact_plan::code_pool::PAGING_AVAILABLE,
            "regenerate the product archive with its current links"
        );
        self.decoder.paged
    }

    const fn with_provider(mut self, bit: u32, linked: bool) -> Self {
        if linked {
            self.property_mask |= bit;
        } else {
            self.property_mask &= !bit;
        }
        self
    }

    /// The presenter reports the failure of an app's own canvas.
    pub const fn with_surface_errors(self, linked: bool) -> Self {
        self.with_provider(links::SURFACE_ERRORS, linked)
    }

    pub const fn with_windows_events(self) -> Self {
        self.with_provider(links::WINDOWS_EVENTS, true)
    }

    pub const fn windows_events(self) -> bool {
        self.property_mask & links::WINDOWS_EVENTS != 0
    }

    pub fn windows_display(self) -> bool {
        self.native
            .is_some_and(|tables| tables.windows_display.is_some())
    }

    fn windows_forms(self) -> bool {
        self.native
            .is_some_and(|tables| tables.windows_display == Some(true))
    }

    pub const fn with_clipboard_writer(self, linked: bool) -> Self {
        self.with_provider(CLIPBOARD_WRITER, linked)
    }

    pub const fn with_orientationlock(self, linked: bool) -> Self {
        self.with_provider(ORIENTATIONLOCK, linked)
    }

    pub const fn with_wakelock(self, linked: bool) -> Self {
        self.with_provider(WAKELOCK, linked)
    }

    /// The Format-7 admitted-table mask for this product (`LLP 1248` D4).
    /// Admits `BASE_MASK` on plain products and adds `COMPONENT_MASK | FRAMES_MASK`
    /// whenever `DECODE_COMPONENTS` is set on `property_mask` (typed routes OR
    /// compiled components), independently of `COMPONENTS` execution linking.
    pub const fn admitted_tables_mask(&self) -> u128 {
        exact_plan::input::Tables {
            components: self.property_mask & DECODE_COMPONENTS != 0,
            paginated: self.property_mask & PAGINATED != 0,
            failures: matches!(self.data, Some(d) if d.failures),
            timer_delays: self.property_mask & TIMERS != 0 && self.decoder.tables.timer_delays,
            ..self.decoder.tables
        }
        .mask()
    }

    pub const fn selection(&self) -> u32 {
        (match self.styles {
            None => 0,
            Some(s) => {
                (if s.bind.is_some()
                    && (self.product.is_none() || self.property_mask & POSITION_CHOICES != 0)
                {
                    BOUND_STYLE
                } else if s.bind.is_some() || matches!(s.paint, Some(p) if p.bind.is_some()) {
                    STYLE_MASK
                } else {
                    STYLED
                }) | (if s.baked.is_some()
                    || s.paint.is_some()
                    || matches!(self.native, Some(n) if n.sheet_headers.is_some())
                {
                    MOUNTED_STYLE
                } else {
                    0
                }) | (if s.borders.is_some() { BORDERS } else { 0 })
            }
        }) | (if self.run.is_some() { STATEFUL } else { 0 })
            | (if self.columns.is_some() { CARRIED } else { 0 })
            | (self.property_mask & links::PROPERTY_SELECTION)
            | (if matches!(self.data, Some(d) if d.mutation_owners) {
                MUTATION_OWNERS
            } else {
                0
            })
            | (if matches!(self.data, Some(d) if d.schedule) {
                SCHEDULED
            } else {
                0
            })
    }

    #[inline]
    fn selected_columns<const SELECT: u32>(&self) -> Option<&'static ColumnLink> {
        if SELECT & CARRIED != 0 {
            self.columns
        } else {
            None
        }
    }
    pub const fn in_column(self, column: StyleColumn) -> Self {
        Self {
            style_column: Some(column),
            ..self
        }
    }

    pub const fn inspection_tables<const SELECT: u32>(&self) -> u128 {
        let tables = if self.product.is_some() {
            self.admitted_tables_mask()
        } else {
            exact_plan::table_id::ALL_MASK
        };
        let tables = if matches!(self.data, Some(d) if d.failures) {
            tables
        } else {
            tables & !exact_plan::table_id::FAILURE_MASK
        };
        if self.admits_pages::<SELECT>() {
            tables
        } else {
            tables & !exact_plan::table_id::PAGINATED_MASK
        }
    }

    const fn admits_pages<const SELECT: u32>(&self) -> bool {
        SELECT & self.property_mask & PAGINATED != 0
            && matches!(self.data, Some(link) if link.paginated)
    }

    /// Use the same presenter for scene publication and admission.
    pub fn uikit_scene(self) -> bool {
        native_tables::uikit_scene(self.admission_host(), self.style_column)
    }

    /// Whether `close()` reaches this host among its window intents, beside `openWindow`.
    pub fn closes_by_intent(self) -> bool {
        self.uikit_scene() || self.admission_host().presenter() == AdmissionHost::AndroidCanvas
    }

    fn admission_host(self) -> AdmissionHost {
        // The test runner can select UIKit and Linux can select GTK. An APK always
        // uses its compiled presenter, even when it can load another plan.
        #[cfg(all(
            not(target_os = "android"),
            any(not(exact_core_product), not(exact_native), target_os = "linux")
        ))]
        if let Some(host) = self.native.and_then(|t| t.host) {
            return host;
        }
        AdmissionHost::CURRENT
    }

    fn lookup<const SELECT: u32>(self) -> impl Fn(&str) -> Option<Lower> {
        self.target_lookup::<SELECT>(self.admission_host())
    }

    fn preview(&self, host: AdmissionHost) -> bool {
        cfg!(not(exact_core_product))
            && host == AdmissionHost::Portable
            && self.native.is_some_and(|tables| tables.preview)
    }

    fn target_lookup<const SELECT: u32>(
        self,
        host: AdmissionHost,
    ) -> impl Fn(&str) -> Option<Lower> {
        let host = host.presenter();
        let preview = self.preview(host);
        let appkit = host == AdmissionHost::AppKit;
        let uikit = native_tables::uikit_scene(host, self.style_column);
        let apple = appkit || uikit;
        let capture = support::CAPTURE_ROWS && (apple || host == AdmissionHost::AndroidCanvas)
            || self.windows_display() && self.property_mask & links::SURFACE_ERRORS != 0;
        let canvas_styles = apple || preview || host == AdmissionHost::AndroidCanvas;
        let clipboard_writer = self.property_mask & CLIPBOARD_WRITER != 0
            && (host.supports_clipboard()
                || host == AdmissionHost::Portable && self.clipboard.is_some());
        let desktop = matches!(host, AdmissionHost::Portable | AdmissionHost::Gtk);
        let routes = appkit
            || desktop && cfg!(not(exact_core_product))
            || cfg!(any(not(exact_native), exact_key_routes));
        let players = AUDIO_REPORTS && (apple || host == AdmissionHost::AndroidCanvas);
        let image_errors = apple
            || players
            || host == AdmissionHost::Gtk
            || (host == AdmissionHost::AndroidCanvas
                && (SURFACES || IMAGE_NODES || SELECT & self.property_mask & IMAGES != 0))
            || (host == AdmissionHost::Portable && self.property_mask & IMAGE_ERRORS != 0);
        #[cfg(all(exact_native, exact_core_product))]
        let authored = false;
        #[cfg(any(not(exact_native), not(exact_core_product)))]
        let authored = host == AdmissionHost::UIKit
            && self.native.and_then(|t| t.host) == Some(AdmissionHost::UIKit);
        move |key| {
            // A build tool can inspect a UIKit target. A running session needs the reader.
            if authored
                && !cfg!(all(exact_native, exact_field_decorations))
                && key == "prop.decorations"
            {
                return None;
            }
            #[cfg(not(exact_core_product))]
            if authored && !cfg!(all(exact_native, exact_inline_atoms)) && key == "prop.atomFaces" {
                return None;
            }
            // UIKIT_TEST drives resize and pointer handlers directly and draws nothing. A
            // native presenter still has to implement each capability.
            if authored
                && (matches!(
                    key,
                    "handlers.event.resize"
                        | "handlers.event.truncationchange"
                        | "value.style.user_select"
                ) || support::drawing_value(key))
            {
                return Some(Lower::Metadata);
            }
            #[cfg(any(not(exact_core_product), exact_delivery_check))]
            if host == AdmissionHost::UIKit && key == DELIVERY_CHECK_KEY {
                return Some(Lower::Metadata);
            }
            #[cfg(feature = "gtk-live")]
            if host == AdmissionHost::Gtk
                && self.native.is_some_and(|tables| tables.live_delivery)
                && key == DELIVERY_CHECK_KEY
            {
                return Some(Lower::Metadata);
            }
            let selected = SELECT & self.property_mask;
            let windows_fields = host == AdmissionHost::Portable && self.windows_forms();
            if host == AdmissionHost::Portable
                && self.windows_display()
                && matches!(
                    key,
                    "command.scrollBy" | "command.scrollBy.page" | "stdlib.scrollMetrics"
                )
            {
                return Some(Lower::Metadata);
            }
            #[cfg(feature = "web-links")]
            if windows_fields
                && key == "command.showFile"
                && self.native.is_some_and(|tables| tables.web_links)
            {
                return Some(Lower::Metadata);
            }
            if windows_fields
                && matches!(
                    key,
                    "command.setSelectionRange" | "handlers.event.compositionstart"
                )
            {
                return Some(Lower::Metadata);
            }
            #[cfg(feature = "scroll-spacing")]
            let spacing = self.native.is_some_and(|tables| tables.scroll_spacing);
            #[cfg(not(feature = "scroll-spacing"))]
            let spacing = false;
            let metadata = |enabled: bool| enabled.then_some(Lower::Metadata);
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            if host == AdmissionHost::UIKit && self.native.is_some_and(|t| t.sequence_metadata(key))
            {
                return Some(Lower::Metadata);
            }
            // The GTK desktop selects `hideWindow` for one plan at a time.
            if matches!(host, AdmissionHost::Portable | AdmissionHost::Gtk)
                && self
                    .native
                    .is_some_and(|tables| tables.portable_metadata(key))
            {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_field_defaults)]
            if self.decoder.tables.field_defaults
                && matches!(
                    key,
                    "table.field_defaults"
                        | "field_defaults.kind.bool"
                        | "field_defaults.kind.number"
                        | "field_defaults.kind.string"
                        | "field_defaults.kind.option"
                        | "field_defaults.kind.list"
                )
            {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_functions)]
            if self.decoder.tables.functions && key == "table.functions" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_live_reads)]
            if self.decoder.tables.lives && key == "table.lives" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_count_scalars)]
            if key == "table.scalar_counts" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_send_keys)]
            if key == "table.send_keys" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_time_zones)]
            if key == "table.time_zones" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_restoration_state)]
            if key == "table.restoration_state" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_surface_colors)]
            if key == "table.surface_colors" {
                return metadata(
                    authored
                        || apple
                        || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk),
                );
            }
            #[cfg(exact_dials)]
            if key == "table.dials" {
                return Some(Lower::Metadata);
            }
            #[cfg(exact_timeouts)]
            if self.decoder.tables.timeouts && key == "table.timeouts" {
                return Some(Lower::Metadata);
            }
            let terminal = self.style_column == Some(StyleColumn::Terminal);
            if cfg!(exact_localized) && support::LOCALIZED.contains(&key) {
                return metadata(SELECT & STATEFUL != 0);
            }
            if appkit && !cfg!(exact_core_no_std) && support::APPKIT_SELECTION.contains(&key) {
                return metadata(!key.starts_with("command.") || selected & HOST_COMMANDS != 0);
            }
            support::lookup_for(key, uikit, host, windows_fields)
                .filter(|rule| {
                    (canvas_styles || (windows_fields || host == AdmissionHost::Gtk) && matches!(key, "style.rotate" | "style.rotate_axis") || !matches!(key, "style.rotate" | "style.rotate_axis" | "style.background_image" | "style.layout_transition"))
                        && (!matches!(rule, Lower::Style(exact_core::style_ir::StylePropId::WRITING_MODE)) || self.native.is_some_and(|n| n.vertical_text))
                        // A terminal cell has one size.
                        && (!cfg!(exact_text_fit) || !terminal || key != "style.fit")
                        && (matches!(host, AdmissionHost::UIKit | AdmissionHost::AndroidCanvas) || !matches!(rule, Lower::Paint(id) if *id == crate::vocab::StyleId::Filter as u16 || *id == crate::vocab::StyleId::TextShadow as u16))
                        && (host != AdmissionHost::Portable || uikit || spacing || !matches!(rule, Lower::Style(p) if p.scroll_spacing()))
                        && (apple || matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas) || !matches!(rule, Lower::Paint(id) if *id == crate::vocab::StyleId::CaretColor as u16))
                })
                .or_else(|| metadata(clipboard_writer && key == "command.copyText"))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && matches!(key, "handlers.event.pan" | "handlers.event.pancancel")))
                .or_else(|| metadata(host == AdmissionHost::Gtk && key.strip_prefix("command.").and_then(text_method).is_some()))
                .or_else(|| metadata(host == AdmissionHost::Gtk && key == "handlers.event.select"))
                .or_else(|| metadata(REVEAL_RESULTS && host == AdmissionHost::Gtk && key == "command.setSelectionRange.then"))
                .or_else(|| (SELECT & CARRIED != 0).then(|| support::screen(host, key, self.property_mask)).flatten())
                .or_else(|| metadata(FORGETS && key == "command.forget"))
                .or_else(|| metadata(uikit && matches!(key, "handlers.event.accessibilityfocuschange" | "handlers.event.-exact-detent-change")))
                .or_else(|| metadata((uikit || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk)) && key == "handlers.event.selectionchange"))
                .or_else(|| metadata((uikit || host == AdmissionHost::Gtk) && key == "command.removeAllRanges"))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && matches!(key, "handlers.event.scrolldragstart" | "handlers.event.scrolldragend" | "handlers.event.scrollsnapchange")))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && matches!(key, "handlers.event.pinch" | "handlers.event.pinchrelease")))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && matches!(key, "handlers.event.compositionstart" | "handlers.event.compositionend")))
                .or_else(|| metadata(apple && key == support::TAB_PRESENTATION))
                .or_else(|| metadata(uikit && matches!(key, support::TAB_ACCESSORY | support::SIZE_CLASSES | support::SCROLL_PHASE)))
                // A test can supply an event even on a host without its provider.
                .or_else(|| metadata(self.columns.is_some_and(ColumnLink::lenient) && matches!(key, "table.module_events" | "completion.module_events")))
                // A test has no layout and reads `none`.
                .or_else(|| metadata(key == support::VISIBLE_KEYS))
                .or_else(|| metadata(PASTES && apple && key == "handlers.event.paste"))
                .or_else(|| metadata(SCROLL_METRICS && (apple || matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas)) && key == "stdlib.scrollMetrics"))
                .or_else(|| metadata(POINT_READS && matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas) && support::POINT_KEYS.contains(&key)))
                .or_else(|| metadata(RANGE_FRAMES && (apple || host == AdmissionHost::Gtk) && key == "stdlib.rangeFrame"))
                .or_else(|| metadata(support::ATOM_PRESS && (apple || host == AdmissionHost::AndroidCanvas) && key == "handlers.event.atompress"))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && support::sound(key)))
                .or_else(|| metadata(support::FRAME_ROWS && host == AdmissionHost::AndroidCanvas && matches!(key,
                    "handlers.event.currententrychange" | "handlers.event.navigatesuccess" | "handlers.event.navigateerror" | "handlers.event.newwindow")))
                .or_else(|| metadata(support::LOST_ROWS && appkit && key == "handlers.event.navigateerror"))
                .or_else(|| metadata(capture && key == "handlers.event.capture"))
                .or_else(|| metadata(image_errors && key == "handlers.event.error"))
                .or_else(|| metadata(players
                    && (native_tables::PLAYER_EVENTS.iter().any(|row| row.1 == key)
                        || apple && native_tables::BUFFER_EVENTS.iter().any(|row| row.1 == key))))
                .or_else(|| metadata(players && apple
                    && (key == native_tables::SPEED_EVENT.1 || key == native_tables::SEEK_EVENT.1)))
                .or_else(|| metadata((apple || host == AdmissionHost::AndroidCanvas) && VIDEO_PICTURE
                    && native_tables::PICTURE_EVENTS.iter().any(|row| row.1 == key)))
                .or_else(|| (routes && key == "command.stopPropagation").then_some(Lower::Metadata))
                .or_else(|| metadata((apple || authored || matches!(host, AdmissionHost::AndroidCanvas | AdmissionHost::Gtk)) && matches!(key,
                    "handlers.event.pointerdown" | "handlers.event.pointermove" | "handlers.event.pointerup" | "handlers.event.pointercancel")))
                // A list with `bind`, which the other hosts refuse, has it.
                .or_else(|| metadata((apple || authored) && key == "handlers.event.delete"))
                .or_else(|| metadata(appkit && (key == "timers.wait.2"
                    || (support::WHEEL_ROWS && support::APPKIT_WHEEL_EVENTS.contains(&key)))))
                .or_else(|| metadata(selected & HOST_COMMANDS != 0 && match key {
                    "command.saveFile.text" => appkit && MAC_TEXT_EXPORT,
                    "command.fastSeek" => (apple && AUDIO_REPORTS) || (support::SEEK_ROWS && host == AdmissionHost::AndroidCanvas),
                    "command.captureScreenshot" => capture,
                    "command.showFile" => support::SHOW_ROWS && (apple || host == AdmissionHost::AndroidCanvas),
                    "command.motion" => support::MOTION_ROWS && (apple || host == AdmissionHost::AndroidCanvas),
                    "command.motion.then" => support::motion_results(apple, host == AdmissionHost::Gtk, host == AdmissionHost::AndroidCanvas),
                    "command.requestPictureInPicture" | "command.exitPictureInPicture" => (apple || host == AdmissionHost::AndroidCanvas) && VIDEO_PICTURE,
                    "command.share" => matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit) || (support::SHARE_ROWS && host == AdmissionHost::AndroidCanvas),
                    "command.scrollIntoView.then" => (apple || host == AdmissionHost::AndroidCanvas) && REVEAL_RESULTS,
                    "command.setSelectionRange.then" => apple && REVEAL_RESULTS,
                    "send.commitTextRange" | "completion.commitTextRange" => apple && TEXT_RANGES,
                    // A test answers it. `contract` refuses each one that a native host could run.
                    "send.@requestPermission" | "completion.@requestPermission" => true,
                    "send.@share" | "completion.@share" => apple && cfg!(any(not(exact_core_product), exact_share_results)) || authored && !cfg!(exact_native),
                    "command.scrollIntoView" | "command.selectText" | "command.setSelectionRange" => apple || host == AdmissionHost::AndroidCanvas,
                    "command.format" => apple || host == AdmissionHost::AndroidCanvas,
                    "command.setRangeText" => apple,
                    "command.flashScrollIndicators" => apple,
                    "command.scrollBy" => apple || matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas),
                    "command.scrollBy.page" => (apple && cfg!(any(exact_page_scroll, not(exact_core_product)))) || matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas),
                    "command.navigate" | "command.traverseHistory" | "command.stopLoading" | "command.clearStorageData" | "command.replyMessage" => support::FRAME_ROWS && host == AdmissionHost::AndroidCanvas,
                    "command.openFind" => apple && support::FIND_ROWS,
                    "command.showPicker" => {
                        apple
                            || host == AdmissionHost::Gtk
                            || (support::PICKER_ROWS && host == AdmissionHost::AndroidCanvas)
                    }
                    "command.canOpenURL" | "command.openURL.reply" => apple && cfg!(any(not(exact_core_product), exact_url_results)),
                    "command.restartSession" => cfg!(any(not(exact_core_product), exact_restart_session))
                        && matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
                        && self.native.is_some_and(|t| t.restart_session),
                    "command.openURL" => url_opener(host, apple, preview),
                    _ => appkit && key.strip_prefix("command.").is_some_and(appkit_command),
                }))
                .or_else(|| metadata(selected & ROOT_FONT != 0 && key == support::ROOT_FONT_KEY))
                .or_else(|| metadata(self.decoder.tables.timer_delays && selected & TIMERS != 0 && key == "table.timer_delays"))
                .or_else(|| metadata(key == "table.refusals" && self.decoder.tables.refusals))
                .or_else(|| metadata(key == "table.page_targets" && self.data.is_some_and(|d| d.reads_page())))
                .or_else(|| metadata(key == "table.mutation_failures" && self.data.is_some_and(|d| d.failures)))
                .or_else(|| metadata(self.admits_pages::<SELECT>() && catalog::PAGE_TABLES.contains(&key)))
                .or_else(|| terminal.then(|| terminal::lookup(key)).flatten())
                .or_else(|| (selected & LISTS != 0).then(|| lists::lookup(key)).flatten())
                .or_else(|| theme::lookup_extra::<SELECT>(self, key))
                .or_else(|| metadata(selected & HIDDEN_TEXT != 0 && key == support::VISIBILITY_KEY))
                // A row with no unit is in the table of the links that select it.
                .or_else(|| metadata(support::unread_key::<SELECT>(self.property_mask, key)))
                .or_else(|| metadata(preview && self.native.is_some_and(|t| t.unpainted) && support::moves_no_box(key)))
        }
    }

    pub fn admit(self, p: &Plan) -> Result<Admission, String> {
        self.admit_with_sites(p, |_, _| {})
    }

    /// The build tool runs outside the target archive. Use the same host
    /// admission as the AppKit session compiled with exact_host_appkit.
    pub fn admit_appkit(self, p: &Plan) -> Result<Admission, String> {
        self.admit_on(AdmissionHost::AppKit, p, |_, _| {})
    }

    /// Inspect a plan using the target presenter's rules, including when cross-compiling.
    pub fn admit_on(
        self,
        host: AdmissionHost,
        p: &Plan,
        site: impl FnMut(AdmissionSite, &str),
    ) -> Result<Admission, String> {
        self.admit_linked_on::<true, { u32::MAX }>(host, p, site)
    }

    /// Inspect a plan as `host` does in a product with this selection.
    pub fn admit_linked_on<const DATA: bool, const SELECT: u32>(
        self,
        host: AdmissionHost,
        p: &Plan,
        site: impl FnMut(AdmissionSite, &str),
    ) -> Result<Admission, String> {
        inspect_selected::<DATA, SELECT, false>(
            p.into(),
            self.target_lookup::<SELECT>(host),
            |_| host,
            &mut code::Scan::default(),
            self,
            site,
        )
    }

    /// Inspect the dynamic product and identify bindings behind value and scope refusals.
    pub fn admit_with_binding_sites(
        self,
        p: &Plan,
        mut site: impl FnMut(exact_plan::BindingsId, &str),
    ) -> Result<Admission, String> {
        self.admit_with_sites(p, |row, key| {
            if let AdmissionSite::Binding(id) | AdmissionSite::NodeBinding(_, id) = row {
                site(id, key);
            }
        })
    }

    /// Report individual plan rows while checking the session's selected links.
    pub fn admit_with_sites(
        self,
        p: &Plan,
        site: impl FnMut(AdmissionSite, &str),
    ) -> Result<Admission, String> {
        self.admit_on(self.admission_host(), p, site)
    }

    /// Admission as a product with this source selection inspects it.
    pub fn admit_selected<const DATA: bool>(self, p: &Plan) -> Result<Admission, String> {
        self.admit_linked::<DATA, { u32::MAX }>(p)
    }

    pub fn admit_linked<const DATA: bool, const SELECT: u32>(
        self,
        p: &Plan,
    ) -> Result<Admission, String> {
        self.inspect_input::<DATA, SELECT, false>(p.into())
    }

    fn inspect_input<const DATA: bool, const SELECT: u32, const DOCUMENT: bool>(
        self,
        input: exact_plan::input::PlanView<'_>,
    ) -> Result<Admission, String> {
        inspect_selected::<DATA, SELECT, DOCUMENT>(
            input,
            self.lookup::<SELECT>(),
            Self::admission_host,
            &mut code::Scan::default(),
            self,
            |_, _| {},
        )
    }

    /// Check that a standalone bytecode unit (such as a collection write-site argument)
    /// uses only opcodes and stdlib entries admitted by these links.
    pub fn check_code(self, p: &Plan, code: exact_plan::Code) -> Result<(), String> {
        let mut admission = Admission::default();
        let lookup = self.lookup::<{ u32::MAX }>();
        code::Scan::default().walk(&p.code_at(code), |i| {
            let name = alloc::format!("{:?}", i.op);
            if !(self.opcodes)(&name) {
                *admission
                    .missing
                    .entry(alloc::format!("opcode.{name}"))
                    .or_default() += 1;
            }
            if i.op == Opcode::Call {
                let f = Stdlib::from_wire(i.args[0] as u8).unwrap();
                let key = alloc::format!("stdlib.{}", f.name());
                if lookup(&key).is_none() {
                    *admission.missing.entry(key).or_default() += 1;
                }
            }
        });
        admission.require_supported()
    }
}
#[cfg(exact_fixed_boxes)]
mod fixed;
#[cfg(exact_fixed_boxes)]
pub use tags::contains_fixed;
pub mod lists;
mod rows;
mod support;
pub use support::{DELIVERY_CHECK, DELIVERY_CHECK_KEY, PAGE_ZOOM_COMMAND, POINT_KEYS};
mod tags;
mod terminal;
mod translate;
use rows::Sources;
#[cfg(not(exact_core_no_std))]
pub use tags::{fixed_boundary, fixed_transition};
pub use tags::{needs_conditional_descriptions, FIXED_EFFECTS};
pub use translate::{
    fixed_position, href, mount_order, out_of_flow_binding, uses_fixed, uses_safe_alignment,
    valid_href_scheme,
};

use exact_plan::{BindingKind, Opcode, Plan, SlotsId, Stdlib, Value};
use support::Lower;

pub use exact_core::vm::{Admission, Counts};

pub use style_selection::{
    binds_focus_or_link, grid_binding, grid_guard_in_scope, grid_style_links, grid_template_id,
    grid_templates, grid_track_count, measures_typography, needs_offset_bases, needs_paint_order,
    paragraph_context_menu, paragraph_menu_veto, paragraph_readers, position_choices, reads_runs,
    selectable_group, selectable_text, selection_binding, style_operand, suppress_focus_ring,
    text_context_menu, typography_style, unread_rows, unread_style, unsupported_blocks,
    uses_appkit_selection_group, uses_focus_ring_override, uses_selectable_paragraph,
    uses_selection_group, uses_text_selection, OffsetLink, StyleOptOuts, OFFSET_BASES,
    PARAGRAPH_MENUS, POSITIONED_VIEWPORT_GEOMETRY,
};
pub use translate::{
    linked_declaration, linked_literal, marks_search_tab, names_text_style, opens_browser,
    plan_uses_hrefs, plan_uses_link_role, rel_search,
};
mod style_selection;
use style_selection::{binding_name, ordinal};
pub(crate) use terminal::style as terminal_style;

mod display_scope;
#[cfg(not(exact_core_no_std))]
pub use display_scope::filter_row_reader;
pub use display_scope::{
    display_in_scope, guard_source, inputs_in_scope, style_in_scope, DisplayScope,
};
mod inspection;
pub use native_tables::{is_refresh_owner, node_binds_refreshing};
mod admission_support;
pub(crate) use admission_support::boot_refused;
use admission_support::inspect_selected;
pub use admission_support::AdmissionSite;
pub use admission_support::{needs_data, needs_failure_records, require_supported, uses_data};

mod tabs;
mod tier2;
pub use tier2::*;
#[cfg(test)]
mod optional;
#[cfg(test)]
mod tests;
pub use columns::TAB_COLUMNS;
#[cfg(test)]
use exact_core::layout_seam::Constraints;
pub use state::{
    delivered_interval, delivered_regions, delivered_rows, delivered_tabs, delivering, delivers,
    rows_beside, DeliveredRegion, DELIVERED,
};
pub use tabs::{
    compact_parent, compact_tabs, customizable_tabs, tab_panels, tab_regions_with,
    tab_regions_without_windows, TAB_REGIONS,
};
#[cfg(test)]
use tests::{admit, boot, DYNAMIC};
