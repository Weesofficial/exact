//! Which plans this presenter can show whole. The rest open through GTK.
use super::*;
use exact_core_plan::{node_bindings, BindingKey};
use exact_plan::{BindingKind, BindingsRow as Binding, NodesRow, Plan};
use exact_schema::{NodeType, PropId, StyleId};

/// `EXACT_WAYLAND=gtk` keeps every plan on GTK. `EXACT_WAYLAND=direct` also
/// admits plans whose buttons and fields leave their look to the platform.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Choice {
    Default,
    Direct,
    Gtk,
}

fn choice() -> Choice {
    match std::env::var_os("EXACT_WAYLAND") {
        Some(s) if s == "direct" => Choice::Direct,
        Some(s) if s == "gtk" => Choice::Gtk,
        _ => Choice::Default,
    }
}

/// A collection that cannot open asks to try again, in a dialog that needs GTK.
#[cfg(feature = "origin")]
pub(in crate::desktop) fn forced() -> bool {
    choice() == Choice::Direct
}

pub(in crate::desktop) fn requested(dev: bool) -> bool {
    !dev && choice() != Choice::Gtk && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub(in crate::desktop) fn try_root<const MOTION: bool>(entry: &LaunchUrl, dev: bool) -> bool {
    !MOTION && entry.url() == "/" && requested(dev)
}

impl Options {
    pub(in crate::desktop) fn prepare_direct(&mut self, p: &Plan, app_id: &str) {
        self.choose(p, app_id, choice());
    }

    pub(super) fn choose(&mut self, p: &Plan, app_id: &str, choice: Choice) {
        let enabled = supports(p) && (choice == Choice::Direct || own_faces(p));
        #[cfg(feature = "commands")]
        let enabled = enabled && self.commands.is_none() && self.member.is_none();
        self.direct_id = enabled.then(|| app_id.to_owned());
        self.text_input = enabled
            && p.nodes
                .iter()
                .any(|n| n.node_type == NodeType::TextInput as u8);
    }
}

fn literal(p: &Plan, b: &Binding, expected: &str) -> bool {
    let value = exact_core_plan::literal_value(p, b);
    value.as_ref().and_then(|v| v.as_str()) == Some(expected)
}

/// Whether an element, or a child that it names, changes while it is pressed.
fn shows_presses(p: &Plan) -> bool {
    use StyleId::{PressBackgroundColor, PressOpacity, PressOpacityTo, PressScale};
    p.looks.iter().any(|look| look.held() == 3)
        || p.bindings.iter().any(|b| {
            matches!(
                b.style_id(),
                Some(PressBackgroundColor | PressOpacity | PressOpacityTo | PressScale)
            )
        })
}

pub(super) fn supports(p: &Plan) -> bool {
    (p.router.is_some() || p.routes.is_empty())
        && p.timers.is_empty()
        && !p.has_live_sources()
        && !p.has_timeouts()
        // Only a GTK window follows the turns of its display.
        && !exact_core_plan::plan_reads_orientation(p)
        && p.keyframes.is_empty()
        && !exact_core_plan::hover_looks(p)
        && !exact_core_plan::focus_looks(p)
        && !shows_presses(p)
        && !entry::may_show_dialog(p)
        && !exact_core_plan::lists::uses_strip(p)
        && !exact_core_plan::any_command(p, |name, _| {
            matches!(
                name,
                "requestFullscreen" | "exitFullscreen" | "removeAllRanges"
            )
        })
        && {
            let inline = exact_core_plan::run_images(p);
            let mut nodes = p.nodes.iter().enumerate();
            nodes.all(|(i, n)| node(p, n, inline.contains(&i)))
        }
}

/// No button or field is left for the platform to draw.
fn own_faces(p: &Plan) -> bool {
    p.nodes.iter().all(|n| {
        let has = |id| node_bindings(p, &n).any(|b| b.is_style(id));
        match NodeType::from_wire(n.node_type) {
            Some(NodeType::Pressable | NodeType::Control) => node_bindings(p, &n)
                .any(|b| b.is_style(StyleId::Appearance) && literal(p, &b, "none")),
            Some(NodeType::TextInput) => has(StyleId::BackgroundColor),
            _ => true,
        }
    })
}

fn node(p: &Plan, n: NodesRow, inline: bool) -> bool {
    use NodeType::*;
    let kind = NodeType::from_wire(n.node_type);
    let admitted = match kind {
        Some(TextInput) => {
            node_bindings(p, &n).all(|b| !b.is_prop(PropId::Type) || literal(p, &b, "text"))
        }
        Some(Control) => {
            node_bindings(p, &n).any(|b| b.is_prop(PropId::Type) && literal(p, &b, "button"))
        }
        Some(Image) if inline => true,
        Some(Image) => node_bindings(p, &n)
            .filter(|b| b.is_prop(PropId::ImageSource))
            .all(|b| !symbolic(p, &b)),
        Some(View | Text | Pressable | List | ScrollView | Head) => true,
        _ => false,
    };
    admitted
        && node_bindings(p, &n).all(|b| binding(p, kind, &b))
        && n.handlers.iter().all(|id| {
            use exact_plan::EventKind::*;
            let handler = p.handler(id);
            matches!(
                handler.event,
                Press | Hover | Input | Change | Submit | Reachstart | Reachend | Load | Error
            ) && !p.hover_pointer(handler)
        })
}

// An icon theme needs GTK. A chosen name can come from any string in the plan.
fn symbolic(p: &Plan, b: &Binding) -> bool {
    match exact_core_plan::direct(p.code(b.expr), exact_plan::Opcode::Str) {
        Some(id) => p.str(exact_plan::StrId(id)).starts_with("symbol:"),
        None => {
            (0..p.strings.len() as u32).any(|i| p.str(exact_plan::StrId(i)).starts_with("symbol:"))
        }
    }
}

fn binding(p: &Plan, kind: Option<NodeType>, b: &Binding) -> bool {
    match b.kind {
        BindingKind::Prop => PropId::from_wire(b.id).is_some_and(|id| {
            use PropId::*;
            match id {
                // Only ordinary single-line editors may share surrounding text.
                SemanticTag if kind == Some(NodeType::TextInput) => false,
                Text
                | Placeholder
                | AccessibilityInvalid
                | AccessibilityLabel
                | Disabled
                | DisabledStyled
                | TestId
                | Type
                | Value
                | Maxlength
                | AccessibilityRole
                | AccessibilityHeadingLevel
                | SemanticTag
                | ViewportFit
                | NavigationScroll
                | NavigationSource
                | NavigationBar
                | NavigationKey
                | NavigationBack
                | FontShorthand
                | Title
                | HeadTitle
                | HeadDescription
                | HeadStatus
                | Loading
                | Fetchpriority
                | AccessibilityLive
                | ImageSource
                | Href
                | Id
                | AccessibilityExpanded
                | AccessibilitySelected
                | AccessibilityChecked
                | AccessibilityPressed
                | AccessibilityBusy
                | AccessibilityControls
                | AccessibilityElementsHidden
                | AccessibilityOrientation
                | ListStyle
                | EstimatedItemHeight
                | Virtualized
                | ListRows
                | ListItemKey
                | ReachMargin
                | ScrollDocument => true,
                other => other.widget_aria().is_some(),
            }
        }),
        BindingKind::Style => StyleId::from_bit(b.id.into()).is_some_and(|id| {
            use StyleId::*;
            match id {
                // Pages scroll down only.
                OverflowX => ["visible", "hidden", "clip"]
                    .iter()
                    .any(|v| literal(p, b, v)),
                GlassTint | PositionArea | ScrollSnapType | ScrollSnapAlign | Transition
                | TouchAction | Scale | Translate | TranslatePercent | TranslateZ | Rotate
                | RotateAxis | Transform | TransformOrigin | Animation | ExitAnimation
                | Hyphens | Direction | CornerShape | CaretColor => false,
                // The package check admits nothing else this cannot draw.
                _ => true,
            }
        }),
    }
}
