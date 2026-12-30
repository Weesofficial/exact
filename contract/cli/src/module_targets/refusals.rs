//! What a target does not do, and what to write instead.

use super::*;
use exact_core_plan::{BindingKey, SuggestionKind};

/// The targets that have a feature, and their names in a message.
type Hosts = (&'static [&'static str], &'static str);
const IOS: Hosts = (&["ios"], "an iOS");
const IOS_AND_WEB: Hosts = (&["ios", "web"], "an iOS or web");
const APPLE: Hosts = (&["ios", "macos"], "an iOS or macOS");
const APPLE_AND_WEB: Hosts = (&["ios", "macos", "web"], "an iOS, macOS or web");

const APPLE_WEB_LINUX: Hosts = (
    &["ios", "macos", "web", "linux"],
    "an iOS, macOS, Linux or web",
);
const APPLE_AND_ANDROID: Hosts = (&["ios", "macos", "android"], "an iOS, macOS or Android");

const APP_HOSTS: Hosts = (
    &["ios", "macos", "android", "linux", "windows", "web"],
    "an iOS, macOS, Android, Linux, Windows or web",
);

/// What the UIKit and AppKit hosts do, some of it also in a browser or on Android.
pub(crate) struct AppleOnly {
    hosts: Hosts,
    pub(super) used: fn(&Plan) -> bool,
    pub(crate) site: fn(&contract_lower::Sites) -> Option<Span>,
    /// What another target does, and the remedy.
    message: &'static str,
}

pub(crate) const APPLE_ONLY: &[AppleOnly] = &[
    AppleOnly {
        // Enable APPLE when the issuing window can answer a pending departure.
        hosts: (&[], ""),
        used: |plan| exact_core_plan::binds_column(plan, PropId::ConfirmLeave as u16),
        site: |sites| sites.confirm_leave,
        message: "cannot present `-exact-confirm-leave`. Keep the pending move in root state and apply it on Discard",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::list_rotors,
        site: |sites| sites.list_rotors,
        message: "cannot offer a VoiceOver rotor. Remove `-exact-rotor` to keep ordinary row navigation",
    },
    AppleOnly {
        hosts: (&["macos"], "a macOS"),
        used: |plan| plan.nodes.iter().any(|node| {
            exact_core_plan::literal_text(plan, &node, PropId::TransferEffect) == Some("copyMove")
        }),
        site: |sites| sites.reorder_copy,
        message: "cannot copy a row with `effectAllowed=\"copyMove\"`. To move rows only, remove `dataTransfer` from the `reorderFor` grip",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::multiple_dates,
        site: |sites| sites.multiple_dates,
        message: "cannot select several dates in one calendar. Remove `multiple` and bind each date input to one string",
    },
    AppleOnly {
        hosts: APPLE_WEB_LINUX,
        used: exact_core_plan::folder_input,
        site: |sites| sites.folder_input,
        message: "cannot choose a folder in a file input. Replace `webkitdirectory` with `multiple` to choose individual files",
    },
    AppleOnly {
        hosts: APP_HOSTS,
        used: exact_core_plan::computed_accept,
        site: |sites| sites.computed_accept,
        message: "cannot read a computed `accept` in a file input. Remove the file input",
    },
    AppleOnly {
        hosts: APPLE,
        used: |plan| exact_core_plan::bar_groups(plan, true),
        site: |sites| sites.compact_group,
        message: r#"cannot use toolbarPlacement="menu". Use a button with a popovertarget that opens a menu"#,
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::title_editor,
        site: |sites| sites.title_editor,
        message: r#"cannot use toolbarPlacement="title". Remove toolbarPlacement and put the input in the page below the header"#,
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::bar_placement,
        site: |sites| sites.bar_placement,
        message: r#"cannot use toolbarPlacement="pinned-trailing" or toolbarPlacement="overflow". On macOS prefer -exact-visibility-priority="high" for a pin. For overflow use a button that opens a menu"#,
    },
    AppleOnly {
        hosts: IOS,
        used: |plan| plan.nodes.iter().any(|node| {
            exact_core_plan::node_bindings(plan, &node).any(|b| b.is_prop(PropId::VisibilityPriority))
            && node.parent.is_some_and(|parent| exact_core_plan::literal_text(
                plan, &plan.node(parent), PropId::ToolbarPlacement
            ) == Some("bottom"))
        }),
        site: |sites| sites.bottom_priority,
        message: "cannot prioritize bottom toolbar buttons. Remove `-exact-visibility-priority` and use an explicit menu for less frequent commands",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::visibility_priority,
        site: |sites| sites.visibility_priority,
        message: "cannot prioritize toolbar buttons. Remove `-exact-visibility-priority` and use an explicit menu for less frequent commands",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::bar_axis,
        site: |sites| sites.bar_axis,
        message: "cannot choose a bar button’s axis. Remove `-exact-bar-axis` outside iOS",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::back_display,
        site: |sites| sites.back_display,
        message: "cannot show a title in place of the Back chevron. Remove `navigationBackDisplay` outside iOS",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::tab_placement,
        site: |sites| sites.tab_placement,
        message: "cannot set a tab apart from the others. Remove `tabPlacement` outside iOS",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::gesture_edges,
        site: |sites| sites.gesture_edges,
        message: "cannot defer system gestures. Remove `-exact-defer-system-gestures` outside iOS",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::list_only,
        site: |sites| sites.list_only,
        message: "cannot limit a date picker to listed days. Remove `-exact-list-only` and check the chosen day in the change action",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::copy_image_required,
        site: |sites| sites.copy_image,
        message: "cannot copy an element with `copyImage`. Replace it with `copyText` to copy a description",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::button_role,
        site: |sites| sites.button_role,
        message: "has no system toolbar buttons. Name the words to show there, such as `-exact-fallback-title=\"Done\"`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::button_spinner,
        site: |sites| sites.button_spinner,
        message: "cannot show a `progress` in a native button. Put it beside the button",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::default_focus,
        site: |sites| sites.default_focus,
        message: "cannot suggest where a screen reader starts. Remove `-exact-accessibility-default-focus`",
    },
    AppleOnly {
        hosts: IOS,
        used: |plan| exact_core_plan::has_accessibility_action(plan, exact_kernel_style::AccessibilityAction::MagicTap),
        site: |sites| sites.magic_tap,
        message: "cannot handle Magic Tap. Remove `-exact-accessibility-action=\"magic-tap\"` and keep the visible button",
    },
    AppleOnly {
        hosts: IOS,
        used: |plan| exact_core_plan::has_accessibility_action(plan, exact_kernel_style::AccessibilityAction::PageNext),
        site: |sites| sites.page_next,
        message: "cannot turn pages during continuous reading. Remove `-exact-accessibility-action=\"page-next\"` and keep the visible button",
    },
    AppleOnly {
        hosts: APPLE,
        used: |plan| exact_core_plan::has_accessibility_action(plan, exact_kernel_style::AccessibilityAction::Escape),
        site: |sites| sites.escape_action,
        message: "cannot handle accessibility Escape. Remove `-exact-accessibility-action=\"escape\"` and keep the visible button",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::input_labels,
        site: |sites| sites.input_labels,
        message: "takes no other spoken names for a button. Remove `-exact-input-labels` and keep one concise `aria-label`",
    },
    AppleOnly {
        hosts: APPLE_AND_ANDROID,
        used: exact_core_plan::button_value,
        site: |sites| sites.button_value,
        message: "has no value for a button. Remove `-exact-accessibility-value` and put the value into `aria-label`",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::select_wheel,
        site: |sites| sites.select_wheel,
        message: "cannot show a select as a wheel. Remove `appearance=\"-exact-wheel\"` to show the menu",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::slider_thumbless,
        site: |sites| sites.slider_thumbless,
        message: "does not support `-exact-thumbless`. Remove `appearance` from this range",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::slider_limits,
        site: |sites| sites.slider_limits,
        message: "allows selection across the whole slider. Remove `-exact-enabled-min` and `-exact-enabled-max`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::slider_neutral,
        site: |sites| sites.neutral_value,
        message: "fills a slider from `min`. Remove `-exact-neutral-value`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::needs_stepper,
        site: |sites| sites.stepper,
        message: "has no native stepper. Remove `appearance=\"-exact-stepper\"` to show a slider",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::color_alpha,
        site: |sites| sites.color_alpha,
        message: "cannot edit the opacity of a color. Remove `alpha` and use a six-digit color",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::activation_point,
        site: |sites| sites.activation_point,
        message: "has no touch of VoiceOver to place. Remove `-exact-accessibility-activation-point`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::critical_alert,
        site: |sites| sites.severity,
        message: "has no caution symbol for an alert. Remove `-exact-severity`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::alert_icon,
        site: |sites| sites.alert_icon,
        message: "has no place for a picture in an alert. Remove the `image`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::speak_as,
        site: |sites| sites.speak_as,
        message: "cannot say how a screen reader reads a text. Remove `speak-as`",
    },
    AppleOnly {
        hosts: (&["macos"], "a macOS"),
        used: exact_core_plan::accepts_first_click,
        site: |sites| sites.accepts_first_click,
        message: "cannot choose whether the click that activates a window presses a button. Remove `-exact-accepts-first-click`",
    },
    AppleOnly {
        hosts: (&["ios", "macos", "android", "web"], "an iOS, macOS, Android or web"),
        used: exact_core_plan::app_region,
        site: |sites| sites.app_region,
        message: "moves a window by its title bar alone. Remove `app-region`",
    },
    AppleOnly {
        hosts: APPLE_WEB_LINUX,
        used: exact_core_plan::access_details,
        site: |sites| sites.access_details,
        message: "cannot offer a list as the details of an element. Remove `aria-details`, and keep the list where a screen reader reaches it",
    },
    // A browser moves its own keyboard, so a shared editor needs no change there.
    AppleOnly {
        hosts: IOS_AND_WEB,
        used: exact_core_plan::native_tables::textarea_dismissal,
        site: |sites| sites.textarea_dismissal,
        message: "cannot dismiss the keyboard by dragging a `textarea`. Omit `keyboardDismissMode` and call `blur()` from a Done button",
    },
    AppleOnly {
        hosts: APP_HOSTS,
        used: |plan| plan.covered_slot().is_some(),
        site: |sites| sites.visit_visible,
        message: "cannot tell with `visitVisible()` whether a page is on screen. Move the task or request to the root component and compare `top(nav).name` in its `when`",
    },
    // For a child on the page, only the source map identifies its placement.
    AppleOnly {
        hosts: APP_HOSTS,
        used: |plan| plan.component_def_timers.iter().any(|row| plan.visit_timers(row.def)),
        site: |sites| sites.page_task,
        message: "cannot run a task in a component on a route screen. Move the task and the state that it uses to the root component, `provide` them there and take them with `inject` (`contract vocab task`)",
    },
];

impl AppleOnly {
    pub(crate) fn refusal(&self, target: &str, span: Span) -> Option<CompileError> {
        let (targets, entries) = self.hosts;
        (!targets.contains(&target)).then(|| {
            let message = if targets.is_empty() {
                format!("`{target}` {}.", self.message)
            } else {
                format!("`{target}` {}, or use it in {entries} entry.", self.message)
            };
            contract_lower::LowerError {
                id: "lower-attr-tag",
                span,
                message,
            }
            .into()
        })
    }
}

pub(crate) fn access_actions_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "ios" | "macos" | "android")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cannot offer another button's press on an element. Remove `aria-actions`. The buttons it names stay available on their own."),
    }.into())
}

pub(crate) fn text_language_refusal(target: &str, span: Span) -> Option<CompileError> {
    let follows = matches!(
        target,
        "web" | "ios" | "macos" | "linux" | "android" | "windows"
    );
    (!follows).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cannot choose glyphs and line breaks by `lang`. Remove `lang` to use the system's language. The web, iOS, macOS, Linux, Android and Windows typeset a text in the language of the nearest `lang`."),
    }.into())
}

/// What a target does with the `list` of a range, or of another field.
pub(crate) fn suggestions_refusal(
    target: &str,
    kind: SuggestionKind,
    span: Span,
) -> Option<CompileError> {
    let (hosts, remedy) = if kind == SuggestionKind::Range {
        ("The web, iOS 26 and later, macOS, Linux and Windows mark", "`{target}` draws a slider without marks. Remove `list`: the slider moves by `step` without it")
    } else if kind == SuggestionKind::Text {
        ("The web, iOS and macOS offer", "`{target}` offers no suggestions for a text field. Remove `list` and show a `button` for each suggestion below the field")
    } else {
        let hosts = if kind == SuggestionKind::Date {
            "The web and iOS offer"
        } else {
            "The web offers"
        };
        (hosts, "`{target}` offers no suggestions for a picker. Remove `list` and show a `button` for each suggestion below the field")
    };
    let shown = target == "web"
        || matches!(
            (target, kind),
            ("linux" | "windows" | "ios" | "macos", SuggestionKind::Range)
                | ("ios" | "macos", SuggestionKind::Text)
                | ("ios", SuggestionKind::Date)
        );
    (!shown).then(|| {
        contract_lower::LowerError {
            id: "lower-attr-tag",
            span,
            message: format!(
                "{}. {hosts} the `option`s of the `datalist`.",
                remedy.replace("{target}", target)
            ),
        }
        .into()
    })
}

/// The first refused `list` of a saved plan, which has no source.
pub(crate) fn saved_suggestions_refusal(plan: &Plan, target: &str) -> Option<CompileError> {
    [
        SuggestionKind::Range,
        SuggestionKind::Text,
        SuggestionKind::Date,
        SuggestionKind::Picker,
    ]
    .into_iter()
    .filter(|&kind| exact_core_plan::suggests(plan, kind))
    .find_map(|kind| suggestions_refusal(target, kind, Span::default()))
}

pub(crate) fn reminder_refusal(plan: &Plan, target: &str) -> Option<CompileError> {
    let clicks = local::notification_clicks(plan);
    let message = if clicks && !matches!(target, "ios" | "macos" | "web") {
        format!("Remove notificationclick on {target}. Use tapUrl on Android and Linux. iOS, macOS and the web deliver reminder clicks.")
    } else if (clicks
        || matches!(target, "ios" | "macos") && local::hears_reminders(plan).is_some())
        && !plan.modules.iter().any(|m| {
            local::provider_interface(plan.str(m.package)) == local::NOTIFICATIONS
                && plan.str(m.declared) == local::SCHEDULE
        })
    {
        let name = if clicks {
            local::NOTIFICATION_CLICK
        } else {
            local::NOTIFICATION_SHOW
        };
        format!("Use {name} with scheduleLocal in the same app.")
    } else if !matches!(target, "ios" | "macos" | "android" | "linux" | "web")
        && local::routed_reminders(plan)
    {
        format!("Remove tapUrl from scheduleLocal on {target}. Use iOS, macOS, Android, Linux or the web to open reminder paths.")
    } else {
        // Another target has no `scheduleLocal`, which its own refusal names.
        let shows_at_once = matches!(target, "linux" | "web");
        let mut times = local::REMINDER_TIMES.iter();
        let time = times.find(|option| shows_at_once && local::reminds_with(plan, option))?;
        format!("Remove `{time}` from scheduleLocal on {target}, or make the call under `if page.platform == \"ios\":`, where `page` is the resource `exactPage()`. On {target} a reminder shows when the call runs.")
    };
    Some(name_error(
        "contract-module-target-unsupported",
        message,
        Span::default(),
    ))
}

/// The remedy for a call on a host that answers other calls of its package or slice.
pub(crate) fn call_refusal(package: &str, operation: &str, target: &str) -> Option<String> {
    use local::clipboard::{CHANGES, HAS_WEB_URL, READ_TEXT, WRITE_HTML, WRITE_URL};
    if (package, operation, target)
        == (
            local::media::PACKAGE_ID,
            local::media::MUTE_VIDEO,
            "android",
        )
    {
        return Some(format!("`{operation}` from `{package}` is not available on `android` yet. It works on iOS and macOS. On `android`, `startVideoRecording` records with sound from start to end."));
    }
    if package == local::background::PACKAGE_ID
        && local::background::CALLS.contains(&operation)
        && matches!(target, "macos" | "android" | "linux" | "windows")
    {
        return Some(format!("`{operation}` from `{package}` is not available on `{target}` yet. It works on iOS. Put the part of the page that calls it in `if page.platform == \"ios\":`."));
    }
    if package != CLIPBOARD {
        return None;
    }
    if operation == local::clipboard::WRITE_ITEMS && !matches!(target, "ios" | "macos") {
        return Some(local::clipboard_items_refusal(target));
    }
    let paste = match target {
        "windows" => "let a person paste into a text field",
        "android" | "web" => "always show the button that pastes, and call `readText` from it",
        "linux" => "follow `clipboardKinds`, which tells whether there is text to paste",
        // iOS and macOS answer every call.
        _ => return None,
    };
    let copy = match target {
        "windows" => "copy the text with `copyText`",
        _ => "copy the text with `writeText`",
    };
    let (hosts, instead) = match (operation, target) {
        (WRITE_HTML, "android" | "linux" | "web") => return None,
        (WRITE_URL, "linux" | "web") | (CHANGES, "linux") => return None,
        (HAS_WEB_URL, _) => ("iOS and macOS", paste),
        (READ_TEXT, "windows") => ("iOS, macOS, Android, Linux and the web", paste),
        (WRITE_HTML, _) => ("iOS, macOS, Android, Linux and the web", copy),
        (WRITE_URL, _) => ("iOS, macOS, Linux and the web", copy),
        (CHANGES, _) => ("iOS, macOS and Linux", paste),
        _ => return None,
    };
    let yet = match target {
        "web" => ", because a page can learn what the clipboard holds only by asking to read it",
        _ if operation == HAS_WEB_URL => "",
        _ => " yet",
    };
    Some(format!(
        "`{operation}` from `@exact/clipboard` is not available on `{target}`{yet}. It works on {hosts}. On `{target}`, {instead}."
    ))
}

/// Options and view properties that `target` cannot honor, with the imported name.
pub(crate) fn option_refusals<'a>(
    plan: &'a Plan,
    target: &'a str,
) -> impl Iterator<Item = (&'a str, String)> {
    use local::clipboard::EXPIRES_IN;
    let calls = plan.modules.iter().filter_map(move |row| {
        if target == "ios"
            || local::provider_interface(plan.str(row.package)) != CLIPBOARD
            || !local::passes(plan.str(row.substitute), EXPIRES_IN)
        {
            return None;
        }
        let why = match target {
            "android" => "Android has no expiry to set. From Android 13 the system clears the clipboard by itself after about an hour".into(),
            _ => format!("the clipboard of `{target}` has no expiry"),
        };
        let call = plan.str(row.declared);
        let name = plan.str(plan.source(row.source).name);
        Some((name, format!("Remove `{EXPIRES_IN}` from `{call}` on `{target}`: {why}.")))
    });
    let preview = plan.views.iter().find(|v| {
        matches!(target, "ios" | "android") && plan.str(v.package) == local::MEDIA_PROVIDER
    });
    calls.chain(preview.into_iter().flat_map(move |view| {
        local::media::WEB_VIEW_PROPS.iter().filter_map(move |prop| {
            uses_view_prop(plan, plan.str(view.tag), prop).then(|| {
                (local::media::VIEW, format!("Viewfinder supports `{prop}` only on the web. Remove `{prop}` on `{target}` to use the default framing."))
            })
        })
    }))
}

pub(crate) fn scroller_style_refusal(target: &str, span: Span) -> Option<CompileError> {
    (target != "macos").then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("Only macOS selects the scrollbar style. Remove `-exact-scroller-style` to use the default scrollbars on `{target}`."),
    }.into())
}

pub(crate) fn scroll_clip_margin_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "android" | "ios" | "macos")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cuts the content of a `scroll` at its edges. Remove `-exact-scroll-clip-margin` and leave room for a shadow inside the `scroll`, such as `padding-top=8 padding-bottom=8`, which makes it 16 taller. iOS, macOS, Android and the web draw past the edges."),
    }.into())
}

/// The `files=` that `target` cannot drag. The web and Windows refuse the link itself.
pub(crate) fn drag_file_refusals(target: &str, sites: &contract_lower::Sites) -> Vec<CompileError> {
    let refusal = |span, message| {
        contract_lower::LowerError {
            id: "lower-attr-value",
            span,
            message,
        }
        .into()
    };
    if target == "android" {
        let message = "`android` does not start drags yet, so `files` in a `DataTransfer` has no effect there. Remove the drag, or use it in an iOS, macOS or Linux entry.";
        // A component that the app uses twice has two lists in one place.
        let lists = BTreeSet::from_iter(&sites.drag_files);
        let lists = lists.into_iter();
        return lists.map(|&span| refusal(span, message.into())).collect();
    }
    if !matches!(target, "ios" | "macos" | "linux") {
        return Vec::new();
    }
    let dragged = |path: &contract_lower::DragPath| {
        let text = path.text.as_str();
        let below = text.strip_prefix("app:/data/").or_else(|| {
            if target == "linux" {
                None
            } else {
                text.strip_prefix("app:/tmp/")
            }
        });
        if let Some(below) = below {
            // What `exact_fs::open_granted_file` opens. The last part of a computed path is open.
            let mut parts = below.split('/');
            if !path.whole {
                parts.next_back();
            }
            return !below.contains(['\\', '%'])
                && parts.all(|part| !matches!(part, "" | "." | ".."));
        }
        if !path.whole {
            return text.starts_with("assets/")
                || "assets/".starts_with(text)
                || "app:/data/".starts_with(text)
                || target != "linux" && "app:/tmp/".starts_with(text);
        }
        let ext = text.rsplit_once('.').map_or("", |(_, ext)| ext);
        text.starts_with("assets/")
            && ["jpg", "jpeg", "png"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
    };
    let works = match target {
        "linux" => "`files` takes JPEG and PNG pictures below `assets/`, and files below `app:/data/` by their exact path, without `..`, `%` or `\\`.",
        _ => "`files` takes JPEG and PNG pictures below `assets/`, temporary files below `app:/tmp/` and readable files below `app:/data/`. Use an exact path without `..`, `%` or `\\`.",
    };
    let refused = sites.drag_paths.iter().filter(|path| !dragged(path));
    let refused: BTreeMap<_, _> = refused.map(|path| (path.span, path)).collect();
    refused
        .into_values()
        .map(|path| {
            let rest = if path.whole { "" } else { "…" };
            refusal(
                path.span,
                format!("`{target}` cannot drag `{}{rest}`. {works}", path.text),
            )
        })
        .collect()
}

pub(crate) fn max_zoom_refusal(target: &str, span: Span) -> Option<CompileError> {
    if matches!(target, "web" | "android" | "ios" | "macos") {
        return None;
    }
    Some(contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` does not zoom a `scroll` yet. Remove `-exact-max-zoom` from this entry. To show more detail, use a button to increase the photo’s `width` and `height`. The web, Android, iOS and macOS zoom it."),
    }.into())
}

pub(crate) fn image_fade_refusal(target: &str, span: Span) -> Option<CompileError> {
    if matches!(target, "web" | "android" | "linux" | "ios" | "macos") {
        return None;
    }
    Some(contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` does not show a stand-in for an `image` or fade its picture in yet. Remove `placeholder` and `fadeDuration` from this entry, and put a smaller `image` under this one. The web, Android, iOS and macOS do both, and Linux shows the stand-in."),
    }.into())
}

pub(crate) fn placement_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "web")).then(|| {
        name_error(
            "route-sheet-target",
            format!("Omit `-exact-sheet-placement` on {target} to use the platform placement."),
            span,
        )
    })
}

pub(crate) fn form_width_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "macos" | "web")).then(|| name_error(
        "route-sizing",
        format!("`{target}` cannot set a form sheet’s preferred width. Omit `width` to use the platform size."),
        span,
    ))
}

pub(crate) fn list_action_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "macos")).then(|| contract_lower::LowerError {
        id: "lower-handler-type", span,
        message: format!("`{target}` cannot complete a `ListActionEvent`. Pass the row key to an explicit button, for example `press=archive(card.id)` with `action archive(id: string)`, and send `archiveCards([id])`."),
    }.into())
}

pub(crate) fn can_select_rows(target: &str) -> bool {
    matches!(target, "ios" | "macos")
}

pub(crate) fn list_selection_refusal(target: &str, span: Span) -> CompileError {
    contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!("List `bind` is unavailable on `{target}`. Remove `bind`, keep selected IDs in app state and use a button to toggle each row."),
        span,
    }.into()
}

/// Only the Apple hosts hide a split's pane and hear the system hide it.
pub(crate) fn pane_choice_refusal(target: &str, name: &str, span: Span) -> Option<CompileError> {
    let read = if can_read_split(target) {
        " `splitCollapsed` tells whether the split shows one column."
    } else {
        ""
    };
    (!matches!(target, "ios" | "macos")).then(|| {
        let message =
            format!("`{target}` cannot hide a split's pane. Keep {name} for iOS and macOS.{read}");
        name_error("route-split-target", message, span)
    })
}

pub use exact_core_plan::{binds_dialog, closes_bound_dialog};

pub(crate) fn can_bind_dialog(target: &str) -> bool {
    matches!(
        target,
        "web" | "ios" | "macos" | "android" | "linux" | "windows" | "terminal"
    )
}

pub(crate) fn dialog_bind_refusal(target: &str, span: Span) -> CompileError {
    contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!(
            "`{target}` does not support dialog `bind`. Use an explicit confirmation view."
        ),
        span,
    }
    .into()
}

pub(crate) fn can_read_split(target: &str) -> bool {
    matches!(target, "ios" | "macos" | "linux" | "windows" | "web")
}

pub(crate) fn package_usage<'a>(package: &str, names: impl Iterator<Item = &'a str>) -> String {
    let calls = names.collect::<Vec<_>>();
    if calls.is_empty() {
        format!("`{package}`")
    } else {
        format!("`{package}` ({})", calls.join(", "))
    }
}

/// Why a target refuses a whole package, for the calls that the app makes.
pub(crate) fn refusal_for_calls<'a>(
    package: &str,
    names: impl Iterator<Item = &'a str>,
    reason: &str,
    target: &str,
) -> String {
    use local::device::{pin_refusal, EXIT_REASONS, PACKAGE_ID, REQUEST_PIN_WIDGET};
    let names: BTreeSet<_> = names.collect();
    let exits = "exitReasons works on Android, iOS and macOS. This platform keeps no such record for an app.";
    let own = [
        (EXIT_REASONS, exits.to_owned()),
        (REQUEST_PIN_WIDGET, pin_refusal(target)),
    ];
    let own = own.into_iter().filter(|(name, _)| names.contains(name));
    let own: Vec<_> = own.map(|(_, reason)| reason).collect();
    if package != PACKAGE_ID || own.is_empty() {
        return reason.into();
    }
    let rest = (own.len() < names.len()).then(|| reason.to_owned());
    rest.into_iter().chain(own).collect::<Vec<_>>().join(" ")
}

pub(crate) fn browser_refusal(target: &str) -> String {
    format!("`Browser` from `@exact/webview` is unavailable on `{target}`. Remove the view and its commands or build a standalone macOS app.")
}
