//! A paragraph's paint-only run data in canonical run order: colour and
//! source (the palette), and inline backgrounds (LLP 1053 §0).
use super::rgba;
use crate::text::backgrounds::{InlineBackground, InlineBorder, InlinePaint};
use crate::text::markup::QUIET;
use crate::text::{Paragraph, RunPaint};
use exact_kernel::{Kernel, NodeRef, NodeType, PropId, StyleId};

pub(super) fn focus_fragments(
    kernel: &Kernel,
    paragraph: &Paragraph,
    palette: &[RunPaint],
    focus: exact_kernel::ViewId,
) -> Vec<super::Shape> {
    let backgrounds: Vec<_> = palette
        .iter()
        .map(|run| {
            let mut at = Some(run.source);
            while let Some(id) = at {
                if id == focus {
                    return Some(InlineBackground {
                        id: focus,
                        color: [255; 4],
                        radii: [const { exact_kernel::Dimension::Points(2.0) }; 4],
                        reach: exact_kernel::InlineEdges::default(),
                        above: 0.0,
                        below: 0.0,
                        border: None,
                        outer: Vec::new(),
                    });
                }
                at = kernel.node(id).and_then(|n| n.parent);
            }
            None
        })
        .collect();
    paragraph
        .inline_backgrounds(&backgrounds, &kernel.env_of(focus))
        .into_iter()
        .map(|paint| *paint.shape())
        .collect()
}

/// One of [`Paragraph::inline_backgrounds`]' paints, moved by `origin`.
pub(super) fn paint_inline(
    backend: &mut dyn super::Backend,
    paint: &InlinePaint,
    origin: (f32, f32),
    ts: tiny_skia::Transform,
) {
    match paint.clone().translated(origin.0, origin.1) {
        InlinePaint::Fill(shape, color) => backend.fill(&shape, color, ts),
        InlinePaint::Border(shape, border) => {
            let InlineBorder {
                widths,
                colors,
                styles,
            } = border;
            let mut fills = super::border::border_fills_styled(&shape, widths, colors, styles);
            fills.extend(super::border::pattern_fills(&shape, widths, colors, styles));
            for fill in &fills {
                backend.fill_border(fill, ts);
            }
        }
    }
}

/// Mirror the canonical run ownership (own text suppresses descendants),
/// retaining paint-only information without adding it to the metric ABI.
pub(crate) fn text_palette(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    dark: bool,
    reveal: Option<exact_kernel::ViewId>,
    out: &mut Vec<RunPaint>,
) {
    let _accent = super::accent_scope(node);
    if node.props.str(PropId::Text).is_some() {
        // A hidden run keeps its advance and paints no glyphs. The ghost's
        // `reveal` is `revealed`, so a label the wrapper hid still draws.
        let color = if super::paints(kernel, node.id, reveal) {
            rgba(node.text_color().resolve(dark))
        } else {
            [0, 0, 0, 0]
        };
        out.push(RunPaint {
            color,
            source: node.id,
        });
    } else {
        for child in node.children() {
            let Some(child) = kernel.node(child) else {
                continue;
            };
            if child.node_type == NodeType::Text && child.is_shown_run() {
                text_palette(kernel, &child, dark, reveal, out);
            } else if child.inline_box().is_some() {
                // An image's run (LLP 1011.002): a box, no glyphs.
                out.push(RunPaint {
                    color: [0, 0, 0, 0],
                    source: child.id,
                });
            }
        }
    }
}

/// Each canonical run's inline `background-color` and border, in
/// [`text_palette`]'s order: its own, else its nearest inline ancestor's
/// (CSS: a container's background and border surround its descendants'
/// fragments), with the ancestors' it stands in under it. The paragraph's
/// own are its box's, painted with the box.
pub(super) fn text_backgrounds(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    dark: bool,
    reveal: Option<exact_kernel::ViewId>,
) -> Vec<Option<InlineBackground>> {
    let mut out = Vec::new();
    collect_backgrounds(kernel, node, None, dark, reveal, &mut out);
    out
}

fn collect_backgrounds(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    inherited: Option<InlineBackground>,
    dark: bool,
    reveal: Option<exact_kernel::ViewId>,
    out: &mut Vec<Option<InlineBackground>>,
) {
    let own = |n: &NodeRef<'_>| {
        let _accent = super::accent_scope(n);
        let color = n
            .style
            .mask
            .has(StyleId::BackgroundColor)
            .then(|| {
                let current = || n.text_color();
                rgba(
                    n.style
                        .background_color
                        .unwrap_or_else(current)
                        .resolve(dark),
                )
            })
            .filter(|c| c[3] != 0);
        let widths = n.inline_border_widths();
        let border = widths
            .iter()
            .any(|w| *w > 0.0)
            .then(|| InlineBorder {
                widths,
                colors: n
                    .style
                    .border_colors(n.text_color())
                    .map(|c| rgba(c.resolve(dark))),
                styles: [
                    n.style.border_style_top,
                    n.style.border_style_right,
                    n.style.border_style_bottom,
                    n.style.border_style_left,
                ],
            })
            .filter(|b| b.colors.iter().any(|c| c[3] != 0));
        (color.is_some() || border.is_some()).then(|| {
            let (above, below) = n.inline_background_block_reach();
            InlineBackground {
                color: color.unwrap_or_default(),
                id: n.id,
                radii: [
                    n.style.border_radius_top_left.clone(),
                    n.style.border_radius_top_right.clone(),
                    n.style.border_radius_bottom_right.clone(),
                    n.style.border_radius_bottom_left.clone(),
                ]
                .map(|d| d.resolve(&kernel.env_of(n.id))),
                reach: n.inline_background_reach(),
                above,
                below,
                border,
                outer: Vec::new(),
            }
        })
    };
    if node.props.str(PropId::Text).is_some() {
        out.push(inherited);
    } else {
        for child in node.children() {
            let Some(child) = kernel.node(child) else {
                continue;
            };
            if child.inline_box().is_some() {
                out.push(None); // an image's run paints its own box
            }
            if child.node_type == NodeType::Text && child.is_shown_run() {
                // A hidden box contributes no background; a visible ancestor
                // still covers its characters.
                // Inside another's, its own paints over that one, each box
                // its own (`InlineBackground::outer`).
                let own = super::paints(kernel, child.id, reveal)
                    .then(|| own(&child))
                    .flatten()
                    .map(|mut own| {
                        if let Some(mut parent) = inherited.clone() {
                            own.outer = std::mem::take(&mut parent.outer);
                            own.outer.insert(0, parent);
                        }
                        own
                    });
                let background = own.or_else(|| inherited.clone());
                collect_backgrounds(kernel, &child, background, dark, reveal, out);
            }
        }
    }
}

/// A text node's presented `color` while a colour animation or transition
/// runs on the node its `color` comes from (LLP 1055.000 D6: an animated
/// `color` is inherited like any computed value).
pub(super) fn presented_color(
    walk: &super::Walk<'_, '_>,
    node: &NodeRef<'_>,
    dark: bool,
) -> Option<[u8; 4]> {
    let moving = moving_color(walk, node);
    match pressed_ink(walk, node, dark) {
        Some((ink, progress)) => {
            let own = moving.unwrap_or_else(|| rgba(node.text_color().resolve(dark)));
            Some(super::presented::press_mix(own, ink, progress))
        }
        None => moving,
    }
}

/// [`presented_color`] where the node's `color` stops at it (a platform
/// field's start, LLP 1104 D4): only its own motion and its own press.
pub(super) fn own_presented_color(
    walk: &super::Walk<'_, '_>,
    node: &NodeRef<'_>,
    dark: bool,
) -> Option<[u8; 4]> {
    let presented = (walk.scene.presented)(node.id);
    let moving = presented.colors.color(exact_motion::Property::Color);
    if node.style.mask.has(StyleId::PressColor) && presented.press_color != 0.0 {
        let own = moving.unwrap_or_else(|| rgba(node.text_color().resolve(dark)));
        let ink = rgba(node.style.press_color.resolve(dark));
        return Some(super::presented::press_mix(own, ink, presented.press_color));
    }
    moving
}

fn moving_color(walk: &super::Walk<'_, '_>, node: &NodeRef<'_>) -> Option<[u8; 4]> {
    // The node's own animation first; else whoever it inherits `color` from.
    if node
        .style
        .animation
        .properties()
        .contains(&exact_motion::Property::Color)
    {
        return (walk.scene.presented)(node.id)
            .colors
            .color(exact_motion::Property::Color);
    }
    let source = node.source_of(StyleId::TextColor)?;
    (walk.scene.presented)(source)
        .colors
        .color(exact_motion::Property::Color)
}

/// The press colour a text shows (LLP 1061 D7), and how far: the nearest
/// node from it up to where its `color` comes from (that node included)
/// whose `:active` sets `color`, as CSS's `color` reaches a
/// subtree. A text with a colour of its own takes only its own press's.
fn pressed_ink(
    walk: &super::Walk<'_, '_>,
    node: &NodeRef<'_>,
    dark: bool,
) -> Option<([u8; 4], f32)> {
    let source = node.source_of(StyleId::TextColor);
    let mut at = Some(node.id);
    while let Some(n) = at.and_then(|id| walk.scene.kernel.node(id)) {
        if n.style.mask.has(StyleId::PressColor) {
            let progress = (walk.scene.presented)(n.id).press_color;
            if progress != 0.0 {
                return Some((rgba(n.style.press_color.resolve(dark)), progress));
            }
        }
        if Some(n.id) == source {
            break;
        }
        at = n.parent;
    }
    None
}

/// The paragraph's run colours with presented ones applied, run by run. A
/// Markdown paragraph's one source run paints as its expanded runs, the
/// quieter roles (markers, quotes) at the web's `opacity: 0.62` (LLP 1045 D3).
pub(super) fn presented_text_colors(
    walk: &super::Walk<'_, '_>,
    node: &NodeRef<'_>,
    paragraph: &Paragraph,
    palette: &mut Vec<RunPaint>,
    dark: bool,
) {
    for run in palette.iter_mut() {
        if let Some(n) = walk.scene.kernel.node(run.source) {
            if let Some(c) = moving_color(walk, &n) {
                run.color = c;
            }
            if let Some((ink, progress)) = pressed_ink(walk, &n, dark) {
                run.color = super::presented::press_mix(run.color, ink, progress);
            }
        }
    }
    if node.props.str(PropId::Markup) == Some("markdown") && palette.len() == 1 {
        let ink = palette[0];
        palette.clear();
        palette.extend(paragraph.runs().iter().map(|run| {
            let mut paint = ink;
            if run.mark & QUIET != 0 {
                paint.color[3] = (f32::from(paint.color[3]) * 0.62).round() as u8;
            }
            paint
        }));
    }
    // After presented colours and Markdown's expansion: a hidden run's ink
    // stays clear, including a colour animation on that run.
    for run in palette.iter_mut() {
        if !super::paints(walk.scene.kernel, run.source, walk.reveal) {
            run.color = [0, 0, 0, 0];
        }
    }
}
