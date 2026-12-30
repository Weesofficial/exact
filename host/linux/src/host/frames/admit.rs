//! Refuse at opening what a frame would leave out.
use crate::host::admit;
use exact_core_plan::{presentation::turns_flat, BindingKey};
use exact_motion::Keyframes;
use exact_plan::{Opcode, Plan, Stdlib, StrId};
use exact_schema::{NodeType, PropId, StyleId};

/// The styles that this host draws and the bitmap painter does not.
const DRAWN: [StyleId; 26] = {
    use StyleId::*;
    [
        Translate,
        TranslatePercent,
        // Without a perspective, depth moves nothing.
        TranslateZ,
        Scale,
        Rotate,
        // `turns_flat` reads it with the angle.
        RotateAxis,
        Transition,
        Animation,
        FontWeight,
        FontStyle,
        FontFamily,
        FontVariantNumeric,
        LineHeight,
        LetterSpacing,
        LineClamp,
        TextOverflow,
        TextDecorationLine,
        TextDecorationColor,
        TextWrapStyle,
        Appearance,
        // A frame has no pointer, selection or browser menu.
        TouchCallout,
        Cursor,
        UserSelect,
        PointerEvents,
        ColorScheme,
        Mode,
    ]
};

/// Whether a frame shows what this property asks for, or has nothing to show for it.
fn shown(prop: PropId) -> bool {
    use PropId::*;
    prop.name().starts_with("accessibility")
        || matches!(
            prop,
            Text | ImageSource
                | Id
                | TestId
                | NativeId
                | Lang
                | Type
                | Disabled
                | DisabledStyled
                | Focusable
                | TabIndex
                | Inert
                | Href
                | SemanticTag
                | NavigationKey
                | NavigationBack
                | HeadTitle
                | HeadDescription
                | Command
                | Commandfor
                | Closedby
                | Autofocus
        )
}

const CALLER: (&str, &str) = ("frames", "an app for frames");

/// Make each box that declares `overflow-y` of `auto` or `scroll` a scroll view, as a build for
/// a named target does.
pub(super) fn scrollers(plan: &mut Plan) -> Result<(), String> {
    for at in 0..plan.nodes.len() {
        let node = plan.node(exact_plan::NodesId(at as u32));
        let kind = NodeType::from_wire(node.node_type);
        let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
        let Some(down) = bindings.find(|b| b.is_style(StyleId::OverflowY)) else {
            continue;
        };
        let scrolls = matches!(down.direct_text(plan), Some("auto" | "scroll"));
        match kind {
            Some(NodeType::View) if scrolls => {
                plan.nodes.to_mut()[at].node_type = NodeType::ScrollView as u8;
            }
            Some(NodeType::ScrollView) if scrolls => {}
            Some(NodeType::ScrollView) => {
                return Err(
                    "frames scroll up and down only. Give the scroll overflow-y=\"auto\"".into(),
                );
            }
            _ => admit::style(plan, &down, StyleId::OverflowY, CALLER, &[])?,
        }
    }
    Ok(())
}

pub(super) fn admit(plan: &Plan) -> Result<(), String> {
    if plan.root_settings_required() {
        return Err("remove persist and setLocale. Frames keep no settings".into());
    }
    if !plan.modules.is_empty() || !plan.tools.is_empty() || !plan.surfaces.is_empty() {
        return Err(
            "remove native modules, tools and embedded surfaces from an app for frames".into(),
        );
    }
    let answered = |name| {
        exact_plan::host_owned_source(name) && !matches!(name, "exactViewport" | "exactTime")
    };
    let mut asked = plan.resources.iter().map(|row| plan.str(row.source));
    if let Some(name) = asked.find(|name| answered(name)) {
        return Err(format!(
            "remove {name}(). Frames cannot answer it. Pass the value to a root action"
        ));
    }
    if exact_core_plan::plan_reads_orientation(plan) {
        return Err(
            "remove orientationType and orientationAngle. A frame has no display. Compare width with height"
                .into(),
        );
    }
    if !plan.sounds.is_empty() {
        return Err("remove the sounds. Frames play none".into());
    }
    for row in plan.keyframes.iter() {
        let name = plan.str(row.name);
        let rule =
            Keyframes::parse(plan.str(row.css)).map_err(|e| format!("@keyframes {name}: {e:?}"))?;
        for stop in rule.0.iter() {
            let other = stop
                .values
                .iter()
                .find(|value| !super::motion::plays(value.0));
            let other = other.map(|value| value.0.name());
            if let Some(property) = other.or(stop.transform.as_ref().map(|_| "transform")) {
                return Err(format!(
                    "@keyframes {name} moves {property}. Frames animate opacity, translate, scale, rotate and background-color"
                ));
            }
        }
    }
    for node in plan.nodes.iter() {
        let kind = NodeType::from_wire(node.node_type).ok_or("unknown node")?;
        use NodeType::{Control, Head, Image, Pressable, ScrollView, Text, View};
        let drawn = [View, ScrollView, Text, Image, Pressable, Control, Head];
        if !drawn.contains(&kind) {
            return Err(format!(
                "frames cannot draw {}. Use boxes, text, images and buttons",
                kind.name()
            ));
        }
        let bindings = || node.bindings.iter().map(|id| plan.binding(id));
        let control = bindings()
            .find(|b| kind == Control && b.id == PropId::Type as u16 && b.style_id().is_none());
        if kind == Control && control.and_then(|b| b.direct_text(plan)) != Some("button") {
            return Err("frames draw buttons and no other form control".into());
        }
        let dialog = bindings()
            .any(|b| b.is_prop(PropId::SemanticTag) && b.direct_text(plan) == Some("dialog"));
        // The painter draws a dialog's own surface, and does not move that.
        if dialog && bindings().any(|b| b.style_id().is_some_and(super::motion::moves)) {
            return Err("a dialog takes no transition, animation or transform in frames. Put them on a box inside it".into());
        }
    }
    for binding in plan.bindings.iter() {
        if binding.is_style(StyleId::OverflowY) {
            // `scrollers` has read it with its node.
        } else if let Some(style) = binding.style_id() {
            if style == StyleId::Rotate && !turns_flat(plan, &binding) {
                return Err(
                    "remove the axis from rotate. Frames turn a box in its own plane".into(),
                );
            }
            admit::style(plan, &binding, style, CALLER, &DRAWN)?;
        } else if let Some(prop) = PropId::from_wire(binding.id).filter(|prop| !shown(*prop)) {
            return Err(format!("remove {} from an app for frames", prop.name()));
        }
    }
    let refused = admit::instruction(plan, |ins| match ins.op {
        Opcode::Command => {
            let name = plan.str(StrId(ins.args[0] as u32));
            let shown = match name {
                // Without a dialog, `close` asks for the end of a window.
                "close" => ins.args[1] != 0,
                "focus" | "blur" | "preventDefault" | "stopPropagation" => true,
                "showModal" => true,
                _ => false,
            };
            let moves = name.starts_with(exact_plan::MOTION_THEN);
            let name = if moves { "motion" } else { name };
            (!shown).then_some(name)
        }
        Opcode::Call => match Stdlib::from_wire(ins.args[0] as u8)? {
            Stdlib::Frame => Some("frame"),
            Stdlib::Measure => Some("measure"),
            Stdlib::LangOf => Some("langOf"),
            Stdlib::ElementFromPoint => Some("elementFromPoint"),
            Stdlib::ElementsFromPoint => Some("elementsFromPoint"),
            _ => None,
        },
        _ => None,
    });
    refused.map_or(Ok(()), |name| {
        Err(format!("remove {name}(). Frames cannot answer it"))
    })
}

#[test]
fn frames_ignore_touch_callout() {
    let plan = contract::compile(
        "component App:\n  view:\n    text \"Hold\" -webkit-touch-callout=\"none\"\n",
    )
    .unwrap();
    admit(&plan).unwrap();
}
