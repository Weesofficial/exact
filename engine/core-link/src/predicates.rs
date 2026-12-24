//! Plan-level capability predicates shared across build tools and `exact-core-link` (`P9`).

use crate::paint::{field, PaintField};
use crate::style::paint_values::{active_text, has_style_value, literal_none, TRANSLATIONS};
use exact_core_plan::{binding_literal_value, node_bindings, BindingKey};
use exact_kernel_style::{
    generated::{NodeType, PropId},
    StyleId,
};
use exact_plan::{BindingsRow, Opcode, Plan, Value};

/// Whether `p` declares any `Image` node (`LLP 1224.000` D2).
pub fn plan_uses_images(p: &Plan) -> bool {
    p.nodes.iter().any(|n| n.node_type == NodeType::Image as u8)
}

/// Only image listeners select the canvas result queue. Native views have their own load events.
pub fn plan_uses_image_events(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        n.node_type == NodeType::Image as u8
            && n.handlers.iter().any(|id| {
                matches!(
                    p.handler(id).event,
                    exact_plan::EventKind::Load | exact_plan::EventKind::Error
                )
            })
    })
}

/// Whether `p` declares >= 2 `tab` routes and may mount a native root `role="tablist"`
/// without `appearance="none"` whose `role="tab"` children carry symbols or bundled PNGs
/// (`LLP 1059` / `LLP 1212` native `UITabBarController` projection).
///
/// Conservative for dynamic roles/sources and repeated `for`-generated tab templates so a
/// build never omits `TabBarHost.swift` when the engine projects `Table::TabBar`.
pub fn plan_uses_native_tab_bar(p: &Plan) -> bool {
    any_native_tab_bar(p, |_| true)
}

/// Check individual lists because a page can also have text-only tabs.
pub fn any_native_tab_bar(p: &Plan, include: impl Fn(exact_plan::NodesId) -> bool) -> bool {
    if p.routes.iter().filter(|r| r.tab).nth(1).is_none() {
        return false;
    }
    let may_have_role = |n: &exact_plan::NodesRow, expected: &str| {
        node_bindings(p, n).any(|b| {
            b.is_prop(PropId::AccessibilityRole)
                && b.direct_text(p).is_none_or(|role| role == expected)
        })
    };
    let is_literal_appearance_none = |n: &exact_plan::NodesRow| {
        node_bindings(p, n)
            .any(|b| b.is_style(StyleId::Appearance) && b.direct_text(p) == Some("none"))
    };
    // A for inside an if has no direct node parent until the enclosing arm.
    let parent = |node: &exact_plan::NodesRow| {
        exact_core_plan::enclosing_row(p, node).map(|id| id.0 as usize)
    };
    let may_have_tab_image = |tab_idx: usize| {
        p.nodes.iter().any(|child| {
            parent(&child) == Some(tab_idx)
                && child.node_type == NodeType::Image as u8
                && node_bindings(p, &child).any(|b| {
                    b.is_prop(PropId::ImageSource)
                        && b.direct_text(p).is_none_or(|src| {
                            src.starts_with("symbol:")
                                || exact_core_plan::native_tables::bundled_tab_icon(src)
                        })
                })
        })
    };
    p.nodes.iter().enumerate().any(|(bar_idx, n)| {
        if !include(exact_plan::NodesId(bar_idx as u32))
            || !may_have_role(&n, "tablist")
            || is_literal_appearance_none(&n)
        {
            return false;
        }
        let mut sym_tabs = 0usize;
        for (idx, child) in p.nodes.iter().enumerate() {
            if parent(&child) == Some(bar_idx)
                && may_have_role(&child, "tab")
                && may_have_tab_image(idx)
            {
                sym_tabs += 1;
                if sym_tabs == 2 || (child.parent.is_none() && child.arm.is_some()) {
                    return true;
                }
            }
        }
        false
    })
}

fn word_binding_active(p: &Plan, b: &BindingsRow, pred: fn(&str) -> bool) -> bool {
    !literal_none(p, b) && any_word(p, b, pred)
}

fn any_word(p: &Plan, b: &BindingsRow, pred: impl Fn(&str) -> bool) -> bool {
    if let Some(val) = exact_core_plan::literal_value(p, b) {
        return val.as_str().is_some_and(pred);
    }
    let mut active = false;
    let closed = exact_core_plan::closed_words(p, b, |w| active |= pred(w));
    !closed || active
}

/// Whether `p` declares any active `backgroundMaterial`, `glassGroup`, `glassInteractive`,
/// or non-button `-exact-glass-tint` binding (`LLP 1053.000`).
pub fn plan_uses_material(p: &Plan) -> bool {
    let is_active_material = |name: &str| exact_kernel_style::generated::material(name).is_some();
    p.nodes.iter().any(|n| {
        let is_button = exact_core_plan::button(p, &n);
        node_bindings(p, &n).any(|b| {
            if b.is_style(StyleId::GlassTint) {
                return !is_button && word_binding_active(p, &b, active_text);
            }
            if b.is_prop(PropId::BackgroundMaterial) {
                return word_binding_active(p, &b, is_active_material);
            }
            let group = b.is_prop(PropId::GlassGroup);
            if !(group || b.is_prop(PropId::GlassInteractive)) || literal_none(p, &b) {
                return false;
            }
            match exact_core_plan::literal_value(p, &b) {
                Some(Value::Number(v)) => group && v.is_finite(),
                Some(Value::Bool(v)) => !group && v,
                Some(_) => false,
                None => true,
            }
        })
    })
}

/// The bindings that can set `backgroundMaterial="progressive-blur"`. A binding whose words cannot be
/// listed counts only in a plan that holds this one.
pub fn progressive_blur_bindings(p: &Plan) -> impl Iterator<Item = exact_plan::BindingsId> + '_ {
    let named = p.strings.iter().any(|s| s == "progressive-blur");
    (0..).zip(p.bindings.iter()).filter_map(move |(id, b)| {
        let blurs = named
            && b.is_prop(PropId::BackgroundMaterial)
            && word_binding_active(p, &b, |w| w == "progressive-blur");
        blurs.then_some(exact_plan::BindingsId(id))
    })
}

/// Only an app that names the material links the code that draws it (P9).
pub fn plan_uses_progressive_blur(p: &Plan) -> bool {
    progressive_blur_bindings(p).next().is_some()
}

/// Whether `p` declares any glass `buttonStyle` (`glass`, `prominent-glass`, `clear-glass`,
/// `prominent-clear-glass`), used by hosts that back glass buttons with a backdrop view.
pub fn plan_uses_glass_button(p: &Plan) -> bool {
    let is_glass_style = |name: &str| {
        matches!(
            name,
            "glass" | "prominent-glass" | "clear-glass" | "prominent-clear-glass"
        )
    };
    p.bindings
        .iter()
        .any(|b| b.is_prop(PropId::ButtonStyle) && word_binding_active(p, &b, is_glass_style))
}

/// Whether `p` declares any native `<button>` carrying non-default `Table::ButtonFace`
/// overrides (`LLP 1069.011.001`). Plain default buttons emit zero rows and stay off `exact_native`.
pub fn plan_uses_button_face(p: &Plan) -> bool {
    exact_core_plan::needs_button_face(p, |b| {
        word_binding_active(p, b, |name| {
            exact_kernel_style::generated::button_style(name).is_some()
        })
    })
}

pub fn plan_uses_android_progress(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        n.node_type == NodeType::Control as u8
            && node_bindings(p, &n)
                .any(|b| b.is_prop(PropId::Type) && b.direct_text(p) == Some("progress"))
    })
}

/// Native control defaults read the same palette as authored colour roles.
pub fn plan_uses_android_palette(p: &Plan) -> bool {
    plan_uses_colour_roles(p)
        || plan_uses_android_progress(p)
        || p.bindings.iter().any(|b| {
            b.is_prop(PropId::ButtonStyle)
                && word_binding_active(p, &b, |name| {
                    exact_kernel_style::generated::button_style(name)
                        .is_some_and(|style| matches!(style.look, "fill" | "soft" | "ua"))
                })
        })
}

/// A clip and its corners must belong to the same node. A bound overflow can change at runtime.
pub fn plan_uses_android_rounded_clips(plan: &Plan) -> bool {
    use crate::paint::PaintValue::{Em, Percent, Points, Rem};
    use crate::Declaration::{Clear, Paint};

    let zero = |b: &BindingsRow, v: &Value| match crate::style::parse(plan, b, v) {
        Some(Clear) => true,
        Some(Paint(op)) => {
            matches!(op.value, Points(n) | Percent(n) | Em(n) | Rem(n) if f32::from_bits(n) == 0.)
        }
        _ => false,
    };
    let mut button_face = None;
    plan.nodes.iter().any(|node| {
        let clips = (exact_core_plan::CLIPS.axes)(plan, &node) != [false; 2]
            || node_bindings(plan, &node).any(|b| {
                (b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY))
                    && b.direct_text(plan).is_none()
            });
        if !clips {
            return false;
        }
        let button = exact_core_plan::button(plan, &node);
        // A button face and the checked radio state can supply corners at presentation time.
        button && *button_face.get_or_insert_with(|| plan_uses_button_face(plan))
            || node_bindings(plan, &node).any(|b| {
                if button && b.is_prop(PropId::AccessibilityRole) {
                    return b.direct_text(plan).is_none_or(|role| role == "radio");
                }
                let paint = b.style_id().and_then(|id| field(id.name()));
                matches!(paint, Some(PaintField::Corner(_)))
                    && !all_closed::<0>(plan, &b, true, &zero)
            })
    })
}

/// A list seek also needs the native scroll view to reveal the mounted row.
pub fn plan_uses_element_scroll(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, n| {
        matches!((name, n), ("scrollIntoView", 4 | 7) | ("scrollBy", 3))
    })
}

/// A swipe can expose children outside an unclipped row even without a reveal command.
pub fn plan_uses_android_overflow(p: &Plan) -> bool {
    p.nodes.iter().any(|node| {
        matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::ScrollView | NodeType::List)
        )
    }) || plan_uses_element_scroll(p)
}

fn field_command(name: &str, n: u64) -> bool {
    matches!(name, "focus" | "blur" | "selectText" | "setRangeText")
        || (name == "setSelectionRange" && n == 3)
}

/// UIKit can install field commands independently of app appearance.
pub fn plan_uses_field_commands(p: &Plan) -> bool {
    exact_core_plan::any_command(p, field_command)
}

fn window_command(name: &str, argc: u64) -> bool {
    exact_core_plan::appkit_command(name) || (name == "focus" && argc == 0)
}

/// Only a bare focus() brings a window forward. Named focus targets a field.
pub fn plan_uses_window_commands(p: &Plan) -> bool {
    exact_core_plan::any_command(p, window_command)
}

/// Host commands share one ordered drain (LLP 1258.001 D3).
pub fn plan_uses_host_commands(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, argc| {
        matches!(name, "setScheme" | "setSelectionRange" | "removeAllRanges")
            || field_command(name, argc)
            || window_command(name, argc)
    })
}

/// Whether `p` invokes `setScheme(...)`.
pub fn plan_uses_set_scheme(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, _| name == "setScheme")
}

/// Whether `p` invokes `openWindow(...)`.
pub fn plan_uses_open_window(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, _| name == "openWindow")
}

/// Whether `p` declares any `color-scheme` binding (`Table::ColourScope` scheme override).
pub fn plan_uses_color_scheme(p: &Plan) -> bool {
    binds_style(p, &[StyleId::ColorScheme])
}

/// Whether `p` declares any `accent-color` binding (`Table::ColourScope` accent override).
pub fn plan_uses_accent_color(p: &Plan) -> bool {
    binds_style(p, &[StyleId::AccentColor])
}

pub fn plan_uses_text_decoration(p: &Plan) -> bool {
    p.bindings
        .iter()
        .any(|b| b.is_style(StyleId::TextDecorationLine) && word_binding_active(p, &b, active_text))
}

pub fn binds_style(p: &Plan, styles: &[StyleId]) -> bool {
    p.bindings
        .iter()
        .any(|b| styles.iter().any(|&id| b.is_style(id)))
}

/// Only baked colours can name a role. The release parser for open values reads sRGB pairs.
pub fn plan_paints_accent(p: &Plan) -> bool {
    use crate::style::{ios_literal, metric_literal_colours};
    use exact_core_plan::paint::PaintValue::Accent;
    use exact_core_plan::{guarded_forms, literal_value, Declaration::Paint};
    let accent = |d| matches!(d, Paint(op) if matches!(op.value, Accent(_)));
    p.bindings.iter().any(|b| {
        let field = b.style_id().and_then(|id| field(id.name()));
        if !matches!(field, Some(PaintField::Background | PaintField::Border(_))) {
            return false;
        }
        if let Some(v) = literal_value(p, &b) {
            return ios_literal(p, &b, &v).is_some_and(accent)
                || crate::METRIC_COLUMNS
                    .iter()
                    .any(|&col| metric_literal_colours(p, &b, &v, col).is_some_and(accent));
        }
        guarded_forms::<{ crate::STYLE_CHOICES }>(p, &b, ios_literal)
            .is_some_and(|forms| forms.into_iter().any(|(_, d)| accent(d)))
    })
}

fn each_expanded(p: &Plan, b: &BindingsRow, value: &Value, check: impl Fn(&Value) -> bool) -> bool {
    use exact_kernel_style::style::metrics;
    if !b.written && value.as_str().and_then(metrics::sheet).is_some() {
        return crate::METRIC_COLUMNS.iter().all(|&column| {
            crate::style::in_column(p, b, value, column)
                .as_ref()
                .is_some_and(&check)
        });
    }
    check(value)
}

fn all_closed<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    allow_identical_arms: bool,
    check: &dyn Fn(&BindingsRow, &Value) -> bool,
) -> bool {
    exact_core_plan::binding_closed_values_with::<SELECT>(p, b, allow_identical_arms, |v| {
        each_expanded(p, b, &v, |ev| check(b, ev)).then_some(())
    })
    .is_some()
}

// Admission and palette selection both need the winning declarations on each side.
#[derive(Clone, Copy, Default)]
struct Edge {
    style: Option<BindingsRow>,
    width: Option<BindingsRow>,
    ink: Option<BindingsRow>,
}

fn edges(p: &Plan, node: &exact_plan::NodesRow) -> ([Edge; 4], Option<BindingsRow>) {
    let mut sides = [Edge::default(); 4];
    let mut text = None;
    for b in node_bindings(p, node) {
        let Some(id) = b.style_id() else { continue };
        let prop = exact_core_plan::style_operand(id);
        if id == StyleId::TextColor {
            text = Some(b);
        } else if let Some(i) = prop.and_then(|v| v.border_style_side()) {
            sides[i].style = Some(b);
        } else if let Some(i) = prop.and_then(|v| v.border_width_side()) {
            sides[i].width = Some(b);
        } else if let Some(PaintField::Border(i)) = field(id.name()) {
            sides[i as usize].ink = Some(b);
        }
    }
    (sides, text)
}

// A longhand can replace just one component of the shorthand. Require the
// same three expressions on every side before relaxing the pattern check.
fn plain_list_borders(p: &Plan) -> bool {
    let parts = |e: Edge| [e.style, e.width, e.ink].map(|part| part.map(|b| b.expr));
    p.looks.is_empty()
        && p.theme.is_empty()
        && p.nodes.iter().all(|node| {
            let sides = edges(p, &node).0.map(parts);
            sides.iter().all(|s| s == &sides[0])
                && match sides[0] {
                    [None, None, None] => true,
                    [Some(style), Some(width), Some(ink)] => {
                        exact_core_plan::plain_list_border(p, style, width, ink)
                    }
                    _ => false,
                }
        })
}

/// An unresolved border style can draw a pattern after the initial paint.
pub fn plan_uses_border_patterns(p: &Plan) -> bool {
    p.bindings.iter().any(border_pattern(p))
}

pub(super) fn border_pattern(p: &Plan) -> impl FnMut(BindingsRow) -> bool + '_ {
    use crate::{Declaration::*, StyleValue::Keyword};
    use exact_scene::KernelBorderStyle as Style;

    let mut list = None;
    let plain = move |b: &BindingsRow, v: &Value| match crate::style::parse(p, b, v) {
        Some(Clear) => true,
        Some(Set(Keyword(k))) => matches!(
            Style::of(k.into()),
            Some(Style::None | Style::Hidden | Style::Solid | Style::Inset)
        ),
        _ => false,
    };
    move |b| {
        b.style_id()
            .and_then(exact_core_plan::style_operand)
            .and_then(|prop| prop.border_style_side())
            .is_some()
            && !all_closed::<0>(p, &b, true, &plain)
            && !*list.get_or_insert_with(|| plain_list_borders(p))
    }
}

/// Whether `p` can emit `Table::ColourRoles` or `ColourScope.accent` at runtime (`P9`, `P13`).
///
/// Delegates declaration parsing to [`crate::style::parse_with_roles`] (`P11`) and enumerates
/// closed binding outcomes with the same border guards as the product links. Returns `false`
/// for `apps/hello` and apps using only fixed/literal colours so they carry zero dynamic-colour
/// host bytes, failing closed (`true`) on open/non-literal colour expressions, metric roles,
/// sliced or role-bound theme tokens, and drawn border sides without a provably literal colour.
pub fn plan_uses_colour_roles(p: &Plan) -> bool {
    use crate::paint::{
        PaintField::{Fill, Stroke},
        PaintValue,
    };
    use crate::style::{parse_with_roles, parse_with_roles_and_themes};
    use crate::Declaration::{Clear, Paint, Set};
    use exact_core::style_ir::StyleValue::{Color, ColorPair, Factor, Keyword};
    use StyleId as K;

    let theme_needs_role = |raw: &str| -> bool {
        let trimmed = raw.trim();
        p.theme.iter().any(|row| {
            let role = p.str(row.role);
            let matches_row = p.str(row.name).eq_ignore_ascii_case(trimmed)
                || (!role.is_empty() && role.eq_ignore_ascii_case(trimmed));
            matches_row
                && (row.slices.len != 0
                    || !role.is_empty()
                    || exact_core_plan::theme_fixed_literal(p, trimmed).is_none())
        })
    };
    let parse_checked = |b: &BindingsRow, v: &Value| {
        if matches!(v, Value::Option(None)) {
            return Some(Clear);
        }
        if v.as_str().is_some_and(theme_needs_role) {
            return None;
        }
        let (decl, read) = parse_with_roles_and_themes(p, b, v, true)?;
        (!read.iter().any(|name| theme_needs_role(name))).then_some(decl)
    };
    let literal_ink = |b: &BindingsRow, v: &Value| {
        matches!(parse_checked(b, v), Some(Set(Color(_) | ColorPair(_))))
    };
    let role_free = |b: &BindingsRow, v: &Value| match parse_checked(b, v) {
        Some(Clear | Set(Color(_) | ColorPair(_))) => true,
        Some(Paint(op)) => matches!(
            (op.field, op.value),
            (_, PaintValue::Pair(_) | PaintValue::None) | (Fill | Stroke, PaintValue::Current)
        ),
        _ => false,
    };
    let shadow = |b: &BindingsRow, v: &Value| parse_checked(b, v).is_some();
    for b in p.bindings.iter() {
        match b.style_id() {
            Some(K::BackgroundColor | K::TextColor | K::TintColor | K::Fill | K::Stroke) => {
                if !all_closed::<0>(p, &b, true, &role_free) {
                    return true;
                }
            }
            Some(K::AccentColor) => return true,
            Some(K::BoxShadow) if !all_closed::<0>(p, &b, true, &shadow) => return true,
            _ => {}
        }
    }

    let silent = |b: &BindingsRow, v: &Value| {
        matches!(
            parse_with_roles(p, b, v, true),
            Some(Clear | Set(Keyword(0 | 1)))
        )
    };
    // The box inspector can prove zero width and inset shading only from literals.
    let zero = |b: BindingsRow| {
        let d = binding_literal_value(p, &b).and_then(|v| parse_checked(&b, &v));
        matches!(d, Some(Set(Factor(bits))) if f32::from_bits(bits) == 0.)
    };
    p.nodes.iter().any(|node| {
        let (sides, text) = edges(p, &node);
        let fixed_text = text.is_some_and(|b| {
            binding_literal_value(p, &b)
                .is_some_and(|v| each_expanded(p, &b, &v, |ev| literal_ink(&b, ev)))
        });
        sides.into_iter().any(|edge| {
            let Some(style) = edge.style else {
                return false;
            };
            if edge.width.is_some_and(zero) || all_closed::<0>(p, &style, true, &silent) {
                return false;
            }
            let inset = binding_literal_value(p, &style).is_some_and(|v| {
                matches!(parse_with_roles(p, &style, &v, true), Some(Set(Keyword(3))))
            });
            let fallback = fixed_text || inset;
            let Some(ink) = edge.ink else {
                return !fallback;
            };
            let safe = |b: &BindingsRow, v: &Value| match parse_checked(b, v) {
                Some(Clear) => fallback,
                Some(Paint(op)) => match op.value {
                    PaintValue::Pair(_) => true,
                    PaintValue::Current => fallback,
                    PaintValue::None => inset,
                    _ => false,
                },
                _ => false,
            };
            // Without a fixed fallback the product must recognise distinct colour arms.
            !all_closed::<{ crate::STYLE_CHOICES }>(p, &ink, fallback, &safe)
        })
    })
}

/// Whether `p` declares any `<dialog>`, `role="alertdialog"`, `popover`, `commandfor`,
/// `popovertarget`, or imperative `showModal`/`close` dialog commands (`P9`, `P11`).
pub fn plan_uses_dialogs(p: &Plan) -> bool {
    exact_core_plan::dialog_commands_required(p) || exact_core_plan::needs_dialogs(p)
}

fn video_nodes(p: &Plan) -> impl Iterator<Item = exact_plan::NodesRow> + '_ {
    let video = NodeType::Video as u8;
    p.nodes
        .iter()
        .filter(move |n| n.node_type == video && !exact_core_plan::native_tables::is_audio(p, n))
}

/// Whether `p` declares a video. Audio uses the same node with a different semantic tag.
pub fn plan_uses_video(p: &Plan) -> bool {
    video_nodes(p).next().is_some()
}

/// Whether a video in `p` can ask a host for native playback controls (`P9`).
pub fn plan_uses_video_controls(p: &Plan) -> bool {
    video_control_sites(p).next().is_some()
}

/// The video `controls` bindings that are not the literal `false`.
pub fn video_control_sites(p: &Plan) -> impl Iterator<Item = exact_core_plan::AdmissionSite> + '_ {
    video_nodes(p)
        .flat_map(|n| n.bindings.iter())
        .filter(move |&id| {
            exact_core_plan::native_tables::requests_playback_controls(p, &p.binding(id))
        })
        .map(exact_core_plan::AdmissionSite::Binding)
}

/// Whether `p` declares any `textarea` with literal `field-sizing="content"` (`LLP 1245.001`, `P9`).
pub fn plan_uses_growing_textarea(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|node| exact_core_plan::Site::growing_textarea(p, &node))
}

/// Whether `p` declares any `NativeView` node (app-owned or package-owned custom view).
pub fn plan_uses_native_views(p: &Plan) -> bool {
    let native_view = NodeType::NativeView as u8;
    p.nodes.iter().any(|n| n.node_type == native_view)
}

/// A text node can own inline runs directly or through a dynamic child site.
pub fn plan_uses_paragraphs(p: &Plan) -> bool {
    p.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(exact_core_plan::mount_parents(p))
        .any(|id| p.node(id).node_type == NodeType::Text as u8)
}

/// A press handler or href on a run needs the geometry of its enclosing paragraph.
pub fn plan_uses_inline_controls(plan: &Plan) -> bool {
    let mut cache = Default::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut cache);
    let text = NodeType::Text as u8;
    plan.nodes.iter().filter(|n| n.node_type == text).any(|n| {
        exact_core_plan::has_press_action(plan, &n)
            && mounts
                .ancestors(&n)
                .iter()
                .any(|&id| plan.node(id).node_type == text)
    })
}

/// Whether `p` declares any inline `<svg>` vector node (`vectors.bin`).
pub fn plan_uses_vectors(p: &Plan) -> bool {
    p.nodes.iter().any(|n| n.node_type == NodeType::Svg as u8)
}

pub use exact_core_plan::{plan_uses_hrefs, plan_uses_link_role};

/// The only member of a constant gesture dataset. Conditional values and
/// additional properties require a host that can rebind the whole program.
pub fn literal_gesture<'a>(p: &'a Plan, b: &exact_plan::BindingsRow) -> Option<&'a str> {
    let mut ops = exact_plan::bytecode::instructions_of(p.read_code_at(b.expr).0);
    let key = ops.next()?.ok()?;
    let value = ops.next()?.ok()?;
    let build = ops.next()?.ok()?;
    if key.op != Opcode::Str
        || value.op != Opcode::Str
        || build.op != Opcode::NativeProps
        || build.args[0] != 1
        || ops.next()?.ok()?.op != Opcode::Return
        || ops.next().is_some()
        || p.strings.get(usize::try_from(key.args[0]).ok()?)? != "exact-gesture"
    {
        return None;
    }
    let text = p.strings.get(usize::try_from(value.args[0]).ok()?)?;
    (!text.trim().is_empty()).then_some(text)
}

/// Whether `p` declares any non-`"none"` `translate` binding on a node not guaranteed to be
/// gesture-owned (`PropId::Dataset` unconditionally setting only `"exact-gesture"`).
///
/// Mirrors `core-engine` `publication.rs`: gesture-owned nodes do not project into `Table::Transform`.
pub fn plan_uses_standalone_translate(p: &Plan) -> bool {
    p.nodes.iter().any(|node| {
        let has_gesture = node_bindings(p, &node)
            .filter(|b| b.is_prop(PropId::Dataset))
            .last()
            .is_some_and(|b| literal_gesture(p, &b).is_some());
        if has_gesture {
            return false;
        }
        node_bindings(p, &node).any(|b| {
            // Standalone translations also accept numeric literals.
            has_style_value(p, &b, TRANSLATIONS)
                && crate::literal_value(p, &b).is_none_or(|v| v.as_str().is_none_or(active_text))
        })
    })
}

/// Select the Android transform table when a painted node reads a translation or planar angle.
pub fn plan_uses_android_transforms(plan: &Plan) -> bool {
    plan_uses_standalone_translate(plan)
        || exact_core_plan::presentation::uses_planar_rotation(plan)
}

/// Whether `p` declares any active `-exact-scroll-edge-effect` binding (`LLP 1172.002` E7, `P9` opt-in).
pub fn plan_uses_scroll_edge(p: &Plan) -> bool {
    use exact_kernel_style::generated::{SafeAreaEdges, ScrollEdgeEffect};
    p.bindings.iter().any(|b| match b.style_id() {
        Some(StyleId::ScrollEdgeEffectHidden) => any_word(p, &b, |w| {
            SafeAreaEdges::bits(w).is_some_and(|bits| bits != 0)
        }),
        Some(StyleId::ScrollEdgeEffect) => any_word(p, &b, |w| {
            ScrollEdgeEffect::parse_style(w).is_some_and(|code| code != 0)
        }),
        _ => false,
    })
}

/// Whether `p` declares pull-to-refresh (`refresh=` handler or `refreshing=` prop)
/// on any `<scroll>` (`ScrollView`) or `<list>` (`List`) node (`P9`).
pub fn plan_uses_refresh(p: &Plan) -> bool {
    refresh_sites(p).next().is_some()
}

pub fn refresh_sites(p: &Plan) -> impl Iterator<Item = exact_core_plan::AdmissionSite> + '_ {
    use exact_core_plan::AdmissionSite;
    p.nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| exact_core_plan::is_refresh_owner(node.node_type))
        .flat_map(move |(index, node)| {
            let owner = exact_plan::NodesId(index as u32);
            let handlers = node
                .handlers
                .iter()
                .filter(move |id| p.handler(*id).event == exact_plan::EventKind::Refresh)
                .map(move |id| AdmissionSite::Handler(owner, id));
            let bindings = node
                .bindings
                .iter()
                .filter(move |id| exact_core_plan::native_tables::binding_is_refreshing(p, *id))
                .map(move |id| AdmissionSite::NodeBinding(owner, id));
            handlers.chain(bindings)
        })
}

pub fn plan_uses_reduced_motion(p: &Plan) -> bool {
    p.resources.iter().any(|row| {
        p.str(row.source) == "exactViewport"
            && p.field_index(row.ty, "prefersReducedMotion").is_some()
    })
}
