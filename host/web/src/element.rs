//! The element a node is on the web: its tag, its attributes and the CSS
//! the host adds to the kernel's — one projection, which the live host
//! creates imperatively and [`super::document`] writes as HTML.
//!
//! @ref LLP 1007 §1 (a bare node is a bare `<div>`) / LLP 1048 D1

#[path = "button_css.rs"]
mod button_css;
#[path = "element_semantic.rs"]
mod semantic;
#[path = "sized_css.rs"]
mod sized;
#[path = "element_svg.rs"]
mod svg;
#[path = "element_symbol.rs"]
pub(super) mod symbol;
pub use button_css::{button_size_words, is_native_button};
use exact_kernel::svg::Paint;
use exact_kernel::SortedMap;
use exact_kernel::{Kernel, NodeFacts, NodeRef, NodeType, PropId, PropValue, StyleId};
pub use semantic::{as_popover_position, attributes_by_data, tab_stop, tags_by_data};
pub(super) use svg::svg_props;
pub use svg::{attribute_rows, svg_props_of};

/// How a projection finds the element an SVG reference names: the kernel's
/// `resolve_id`, or a tree's own (LLP 1055.000 D3). The answer is the view
/// the page names that element's DOM id for, which a document for the
/// JavaScript runtime takes from the element's plan node (`NodeTables::view`).
pub type Resolve<'r> = &'r dyn Fn(exact_kernel::ViewId, &str) -> Option<exact_kernel::ViewId>;

/// A canvas's element hosts its surface element under its children
/// (`glue.js`, LLP 1014 D2): a containing block for it, unless the author
/// positioned the canvas, and a stacking context of its own — the
/// `isolation: isolate` the web's `drawable` implies — so the surface paints
/// above the canvas's background and below its children. A container a
/// button holds is a `<span>` ([`tag_for`]) whose box is still a block unless
/// a row says otherwise, as a `<div>`'s is.
pub(super) fn host_css(kernel: &Kernel, node: &NodeRef<'_>, css: String, tag: &str) -> String {
    let parent = node.parent.and_then(|p| kernel.node(p));
    host_css_of(&node.facts(), parent.map(|p| p.facts()).as_ref(), css, tag)
}

/// Whether a text is its box's text content on the web, not an element box of
/// its own (LLP 1007.001): the only child of a box or a button, with no style
/// row or state look, no prop but its text and no handler — nothing a box of
/// its own could show or hear. Its element stays (the runtime writes its
/// text, the agent reads its node) as `display: contents`, so it makes no
/// box (an inline box under a box that restricts touch, [`contents`]), and a flex
/// box holding it is a block ([`blocks`]): its text is the box's own line
/// boxes, laid out and painted as a stretched style-less block child's are.
/// Only where the two lay out alike — a block, or a flex column that
/// stretches and starts its items — and not where the box's own rows would
/// reach its inline content (`text-overflow`, `line-clamp`).
pub fn folds(
    text: &NodeFacts<'_>,
    parent: &NodeFacts<'_>,
    outer: Option<&NodeFacts<'_>>,
    only_child: bool,
    handled: bool,
) -> bool {
    only_child
        && !handled
        && !text.has_looks
        && text.node_type == NodeType::Text
        && !text.is_inline_run()
        && text.style.mask == exact_kernel::StyleMask::EMPTY
        && text.props.iter().all(|(p, _)| p == PropId::Text)
        && matches!(parent.node_type, NodeType::View | NodeType::Pressable)
        && !parent.style.mask.has(StyleId::TextOverflow)
        && !parent.style.mask.has(StyleId::LineClamp)
        && lays_out_as_block(parent)
        && (parent.node_type != NodeType::Pressable
            || parent.style.display == exact_kernel::Display::Block
            || content_tall(parent, outer))
}

/// A `<button>` that is a block centers its line boxes in its height, so a
/// flex button becomes one only where its height is its content's: none of
/// its own, nothing to grow into, and not stretched across a row by `outer`.
fn content_tall(b: &NodeFacts<'_>, outer: Option<&NodeFacts<'_>>) -> bool {
    use exact_kernel::{AlignItems, AlignSelf, Display, FlexDirection};
    let s = b.style;
    let Some(o) = outer.map(|o| o.style) else {
        return false;
    };
    let sized = !s.height.is_content_sized()
        || !s.min_height.is_content_sized()
        || s.rare.aspect_ratio != Default::default()
        || s.position_type.is_out_of_flow();
    !sized
        && match (o.display, o.flex_direction) {
            (Display::Block, _) => true,
            (Display::Flex, FlexDirection::Column | FlexDirection::ColumnReverse) => {
                s.flex_grow == 0.0 && s.flex_basis.is_content_sized()
            }
            (Display::Flex, _) => match s.align_self {
                AlignSelf::Auto => {
                    !matches!(o.align_items, AlignItems::Normal | AlignItems::Stretch)
                }
                a => a != AlignSelf::Stretch,
            },
            _ => false,
        }
}

/// A box whose one anonymous child lays out as a block's would.
fn lays_out_as_block(b: &NodeFacts<'_>) -> bool {
    use exact_kernel::{AlignItems, Display, FlexDirection, JustifyContent};
    let s = b.style;
    match s.display {
        Display::Block => true,
        Display::Flex => {
            s.flex_direction == FlexDirection::Column
                && matches!(
                    s.justify_content,
                    JustifyContent::Normal | JustifyContent::FlexStart | JustifyContent::Start
                )
                && matches!(s.align_items, AlignItems::Normal | AlignItems::Stretch)
        }
        _ => false,
    }
}

/// [`folds`] for a node of `kernel`, as its tree stands.
pub(super) fn folded(kernel: &Kernel, node: &NodeRef<'_>, handled: bool) -> bool {
    node.node_type == NodeType::Text
        && node.parent.and_then(|p| kernel.node(p)).is_some_and(|p| {
            let outer = p.parent.and_then(|o| kernel.node(o)).map(|o| o.facts());
            folds(
                &node.facts(),
                &p.facts(),
                outer.as_ref(),
                p.child_nodes().len() == 1,
                handled,
            )
        })
}

/// Whether a node of `kernel` holds a folded text: its only child folds.
pub(super) fn holds_folded(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    handled: &dyn Fn(exact_kernel::ViewId) -> bool,
) -> bool {
    let mut children = node.child_nodes();
    let outer = node.parent.and_then(|o| kernel.node(o)).map(|o| o.facts());
    children.len() == 1
        && children.next().is_some_and(|c| {
            c.node_type == NodeType::Text
                && folds(
                    &c.facts(),
                    &node.facts(),
                    outer.as_ref(),
                    true,
                    handled(c.id),
                )
        })
}

/// A box holding a folded text ([`folds`]) is a block, which wraps no
/// anonymous item around its text; a table's element keeps the display
/// HTML's UA sheet gives it (`table-cell`, `table-caption`).
pub fn blocks(mut css: String, holds_folded: bool, node: &NodeFacts<'_>) -> String {
    let table = node
        .props
        .str(PropId::SemanticTag)
        .is_some_and(semantic::not_block);
    if holds_folded && !table {
        css.push_str("display:block;");
    }
    css
}

/// A folded text's CSS ([`folds`]): no box (`display: contents`), or an
/// inline box under a box that restricts touch ([`touch_scoped`]). Chrome
/// 154 lays out the text of a `display: contents` element with a style that
/// keeps no effective `touch-action`, so a touch that starts on its glyphs
/// under a `touch-action: none` pan is the browser's, cancelled after its
/// first move (smoke step 11b); an inline box keeps its ancestors' touch
/// action, at one more layout object (LLP 1007.001 §5).
pub fn contents(css: String, folded: bool, touch_scoped: bool) -> String {
    if !folded {
        return css;
    }
    let mut css = css.replace("display:block;", "");
    css.push_str(if touch_scoped {
        "display:inline;"
    } else {
        "display:contents;"
    });
    css
}

/// Whether a box restricts touch on the web: an authored `touch-action`
/// other than `auto`, or what the page gives `touch-action: none` — a drag
/// timeline's source, a game action, a reorder handle.
pub fn restricts_touch(n: &NodeFacts<'_>) -> bool {
    use exact_kernel::{StyleId, TouchAction};
    (n.style.mask.has(StyleId::TouchAction) && n.style.touch_action != TouchAction::Auto)
        || n.style.mask.has(StyleId::DragTimeline)
        || n.props.str(PropId::Action).is_some()
        || n.props.str(PropId::ReorderFor).is_some()
}

/// A node of `kernel`'s CSS with its fold's ([`contents`]), as its tree stands.
pub(super) fn folded_css(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    css: String,
    handled: bool,
) -> String {
    contents(
        css,
        folded(kernel, node, handled),
        touch_scoped(kernel, node),
    )
}

/// Whether a node of `kernel` sits under a box that [`restricts_touch`].
pub(super) fn touch_scoped(kernel: &Kernel, node: &NodeRef<'_>) -> bool {
    let mut up = node.parent;
    while let Some(p) = up.and_then(|p| kernel.node(p)) {
        if restricts_touch(&p.facts()) {
            return true;
        }
        up = p.parent;
    }
    false
}

/// [`host_css`], from a node's facts.
/// `grouped-separator` in this page's column, as a colour row reads it.
fn grouped_separator_color() -> Option<exact_kernel::ColorValue> {
    let name = exact_kernel::StyleValue::Text("-exact-grouped-separator".into());
    let value = exact_kernel::style::metrics::of(StyleId::BorderColorBottom, &name)??;
    let mut style = exact_kernel::StyleProps::default();
    style.set_dynamic(StyleId::BorderColorBottom, &value).ok()?;
    style.border_color_bottom
}

pub fn host_css_of(
    node: &NodeFacts<'_>,
    parent: Option<&NodeFacts<'_>>,
    css: String,
    tag: &str,
) -> String {
    host_css_with_assets(node, parent, css, tag, None)
}

pub(super) fn host_css_with_assets(
    node: &NodeFacts<'_>,
    parent: Option<&NodeFacts<'_>>,
    mut css: String,
    tag: &str,
    assets: Option<&std::collections::HashMap<String, String>>,
) -> String {
    if tag == "span" && !node.is_inline_run() && !css.split(';').any(|d| d.starts_with("display:"))
    {
        css.push_str("display:block;");
    }
    if tag == "time" && !node.is_inline_run() && !node.style.mask.has(StyleId::Display) {
        css.push_str("display:block;");
    }
    css = button_css::face(node, css);
    // @ref LLP 1084 D7 — a grouped row's separator, which the page's sheet
    // draws (index.html) in the platform's colour at the foot of its
    // padding box, below its bottom padding.
    if node.props.bool(PropId::GroupedRowSeparator) == Some(true) {
        if let Some(line) = grouped_separator_color() {
            css.push_str("--exact-grouped-separator:");
            exact_kernel::gradient::color_css(&mut css, line);
            css.push(';');
        }
        // Always said, so a grouped list inside the row inherits none. A
        // percentage is of the containing block's width, which a background
        // cannot reach: the line then stands at the content box's foot.
        let mut bottom = String::new();
        crate::css::dimension(&mut bottom, node.style.padding_bottom.clone());
        if bottom.contains('%') || bottom == "auto" {
            bottom = "0px".into();
        }
        css.push_str("--exact-padding-bottom:");
        css.push_str(&bottom);
        css.push(';');
        // After a leading symbol the line starts at the text, the symbol's
        // lead past the content edge (index.html, `grouped-symbol-lead`).
        let mut probe = exact_kernel::StyleProps::default();
        let lead = exact_kernel::StyleValue::Text("-exact-grouped-symbol-lead".into());
        if probe.set_dynamic(StyleId::MarginLeft, &lead).is_ok()
            && probe.mask.has(StyleId::MarginLeft)
        {
            css.push_str("--exact-symbol-lead:");
            crate::css::dimension(&mut css, probe.margin_left.clone());
            css.push(';');
        }
    }
    semantic::popover_position(node, &mut css);
    if node.node_type == NodeType::Canvas {
        if !(css.starts_with("position:") || css.contains(";position:")) {
            css.push_str(semantic::host_position(node));
        }
        if !node.style.mask.has(StyleId::Isolation) {
            css.push_str("isolation:isolate;");
        }
        sized::canvas_css(node, parent, &mut css);
    }
    if is_progress(node) {
        sized::progress_css(node, parent, &mut css);
    }
    // A root is a block formatting context in the kernel, as CSS's root
    // element is: its first child's top margin stays inside it. On the web a
    // root is an element inside `#exact-root`, and the margin would collapse
    // through it to the page, so a block root establishes its own context
    // (LLP 1001 §1). The last `display` wins, as it does in `cssText`.
    if node.is_root
        && css
            .split(';')
            .filter_map(|d| d.strip_prefix("display:"))
            .next_back()
            .is_none_or(|display| display == "block")
    {
        css.push_str("display:flow-root;");
    }
    // @ref LLP 1074 T1 — a root is the containing block of every absolutely
    // positioned box no positioned ancestor holds, as the kernel's is.
    if node.is_root && node.style.position_type == exact_kernel::PositionType::Static {
        css.push_str("position:relative;");
    }
    // A tinted raster's own file (`symbol::tinted_raster`). The mask covers the
    // box's paint too (declared in LLP 1001 §1): an img cannot paint a
    // ::before/::after layer, and keeps its replaced-element sizing.
    if let Some(source) = symbol::tinted_raster(node) {
        let source = match assets {
            Some(assets) => super::document::rewrite_media_asset(assets, "img", "src", source),
            None => std::borrow::Cow::Borrowed(source),
        };
        css.push_str("mask-image:url(");
        css.push_str(&crate::css::css_string(&source));
        css.push_str(");");
    }
    // @ref LLP 1053.000 D4 — linked when the plan names a material.
    if let (Some(name), Some(material)) = (
        node.props.str(PropId::BackgroundMaterial),
        crate::link::linked().materials,
    ) {
        (material.0)(&mut css, name);
    }
    css
}

/// Whether the node is an indeterminate `progress` (LLP 1069.001, amended
/// 2026-10-07), which the page draws as a ring in a box.
fn is_progress(node: &NodeFacts<'_>) -> bool {
    exact_kernel::ControlKind::of(node.node_type, node.props)
        == Some(exact_kernel::ControlKind::Progress)
}

/// Whether the node is a determinate `progress` (LLP 1116 D8): HTML's own
/// `<progress value max>`, which the browser draws and sizes (its UA
/// sheet's `10em` by `1em`, as the kernel's `control::progress_box`).
fn is_progress_bar(node: &NodeFacts<'_>) -> bool {
    exact_kernel::ControlKind::of(node.node_type, node.props)
        == Some(exact_kernel::ControlKind::ProgressBar)
}

/// The element for a node: its type, refined by `semanticTag`. A `<button>`
/// holds only phrasing content, so there a container — a box, a paragraph,
/// a heading, a landmark — is a `<span>` with the same style (LLP 1007 §1).
pub(super) fn tag_for<'a>(node: &NodeRef<'a>, in_button: bool) -> &'a str {
    tag_of(&node.facts(), in_button)
}

/// [`tag_for`], from a node's facts.
pub fn tag_of<'a>(node: &NodeFacts<'a>, in_button: bool) -> &'a str {
    // @ref LLP 1024 D2 — a module node is its custom element, by the name
    // the plan carries, checked again: plan bytes are network bytes.
    if let Some(name) = node
        .props
        .str(PropId::NativeViewModuleName)
        .filter(|n| node.node_type == NodeType::NativeView && module_name(n))
    {
        return name;
    }
    match element(node) {
        "div" | "main" | "header" | "nav" | "section" | "footer" | "article" | "aside" | "hr"
        | "p" | "blockquote" | "ul" | "ol" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            if in_button =>
        {
            "span"
        }
        tag => tag,
    }
}

/// HTML's potential custom element name, lowercase (LLP 1024 D1): the
/// compiler's admission, repeated where plan bytes become a DOM tag.
pub(super) fn module_name(name: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    let word = |w: &str| {
        let mut chars = w.chars();
        chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    name.contains('-') && name.split('-').all(word) && !RESERVED.contains(&name)
}

/// Whether a `<button>` holds the node.
pub(super) fn in_button(kernel: &Kernel, node: &NodeRef<'_>) -> bool {
    let mut parent = node.parent;
    while let Some(p) = parent.and_then(|id| kernel.node(id)) {
        if element(&p.facts()) == "button" {
            return true;
        }
        parent = p.parent;
    }
    false
}

/// A link's `rel`: the author's tokens, then each of `need` it lacks,
/// compared ASCII case-insensitively as HTML's link types are (links.js
/// `written` writes the same as a bound `href`, `target` or `rel` changes).
pub(super) fn link_rel(authored: Option<&str>, need: &[&str]) -> String {
    let mut tokens: Vec<&str> = authored
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect();
    for want in need {
        if !tokens.iter().any(|t| t.eq_ignore_ascii_case(want)) {
            tokens.push(want);
        }
    }
    tokens.join(" ")
}

/// The element for a node wherever it is: its type, refined by `semanticTag`.
/// A URL that leaves the app: an absolute `http(s)` one, or scheme-relative.
/// A path, or a relative URL, stays in it (the native hosts' rule).
pub fn leaves_app(href: &str) -> bool {
    let h = href.trim_start().to_ascii_lowercase();
    h.starts_with("http:") || h.starts_with("https:") || h.starts_with("//")
}

fn element(node: &NodeFacts<'_>) -> &'static str {
    if node.node_type == NodeType::TextInput
        && node.props.str(PropId::SemanticTag) == Some("textarea")
    {
        return "textarea";
    }
    if node.props.has_link_destination()
        && (node.is_inline_run() || node.node_type == NodeType::Pressable)
    {
        return "a";
    }
    if let Some(t) = node.props.semantic_element() {
        return t;
    }
    match node.node_type {
        NodeType::View | NodeType::List | NodeType::NativeView => "div",
        // @ref LLP 1055 D4 — real inline SVG, created in the SVG namespace.
        NodeType::Svg => "svg",
        NodeType::SvgGroup => "g",
        NodeType::SvgPath => "path",
        NodeType::SvgPolyline => "polyline",
        NodeType::SvgPolygon => "polygon",
        NodeType::SvgCircle => "circle",
        NodeType::SvgLine => "line",
        NodeType::SvgRect => "rect",
        NodeType::SvgEllipse => "ellipse",
        NodeType::SvgViewport => "svg",
        NodeType::SvgDefs => "defs",
        NodeType::SvgLinearGradient => "linearGradient",
        NodeType::SvgRadialGradient => "radialGradient",
        NodeType::SvgStop => "stop",
        NodeType::SvgUse => "use",
        NodeType::SvgSymbol => "symbol",
        NodeType::SvgClipPath => "clipPath",
        NodeType::SvgMarker => "marker",
        NodeType::SvgMask => "mask",
        NodeType::SvgPattern => "pattern",
        NodeType::SvgForeignObject => "foreignObject",
        NodeType::SvgFilter => "filter",
        // @ref LLP 1055.000 D14 — a primitive's tag is its `fe` prop.
        NodeType::SvgFe => {
            let fe = node.props.str(PropId::Fe).unwrap_or("");
            FE_TAGS
                .iter()
                .find(|t| **t == fe)
                .copied()
                .unwrap_or("feFlood")
        }
        NodeType::SvgText => "text",
        NodeType::SvgTSpan => "tspan",
        NodeType::ScrollView => "div",
        NodeType::Text => {
            if node.is_inline_run() {
                "span"
            } else if exact_kernel::control::is_option_node(node.node_type, node.props) {
                // @ref LLP 1069.001 D2 — the select's own options.
                "option"
            } else {
                match heading_level(node) {
                    Some(1) => "h1",
                    Some(2) => "h2",
                    Some(3) => "h3",
                    Some(4) => "h4",
                    Some(5) => "h5",
                    Some(6) => "h6",
                    _ => "div",
                }
            }
        }
        NodeType::Image => "img",
        NodeType::TextInput => "input",
        NodeType::Pressable => "button",
        NodeType::Control if node.props.str(PropId::Type) == Some("select") => "select",
        // @ref LLP 1069.011 D8 — a native button is the browser's own.
        NodeType::Control if node.props.str(PropId::Type) == Some("button") => "button",
        // An indeterminate progress is a box the page draws a ring in
        // (LLP 1069.001, amended 2026-10-07): HTML's own draws a bar.
        NodeType::Control if is_progress(node) => "div",
        NodeType::Control if is_progress_bar(node) => "progress",
        NodeType::Control => "input",
        NodeType::Canvas => "canvas",
        NodeType::WebView => "iframe",
        // @ref LLP 1042 §8 — HTML's `audio` is the media node marked so.
        NodeType::Video if node.props.str(PropId::SemanticTag) == Some("audio") => "audio",
        NodeType::Video => "video",
        // Never created: a head is the page's `<head>` (LLP 1048.003 D1).
        NodeType::Head => "template",
    }
}

/// A text block's heading level, when it is a heading: `role="heading"`,
/// by the kernel's `Props::heading` (LLP 1115.000 D12.5). An `aria-level`
/// alone makes none, here as on every host: the block stays a `div`, where
/// Chrome's accessibility tree ignores the level. HTML's `h1`–`h6` carry
/// levels 1–6 into that tree; a deeper level is a `div` with its
/// `role="heading"`. `index.html` resets the UA heading styles, so the box
/// stays a bare div's. The tag is fixed at creation; a level bound to data
/// that changes later still reaches `aria-level`.
fn heading_level(node: &NodeFacts<'_>) -> Option<i64> {
    if node.node_type != NodeType::Text || node.is_inline_run() {
        return None;
    }
    node.props.heading()
}

/// The filter primitives' tags (LLP 1055.000 D14), as `fe` holds them.
const FE_TAGS: [&str; 24] = [
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDropShadow",
    "feFlood",
    "feFuncR",
    "feFuncG",
    "feFuncB",
    "feFuncA",
    "feGaussianBlur",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "feSpecularLighting",
    "feTile",
    "feTurbulence",
    "feDistantLight",
    "fePointLight",
    "feSpotLight",
];

/// Props as DOM attributes/properties. Names are the DOM's.
/// The rows a node's `cssText` carries. A nested `svg` takes `x`, `y`,
/// `width` and `height` as attributes instead ([`props_for`]): Chrome 154
/// lays one out from its attributes and ignores those CSS properties
/// (LLP 1055.000 D4).
pub(super) fn css_style<'a>(
    kernel: &Kernel,
    node: &NodeRef<'a>,
) -> std::borrow::Cow<'a, exact_kernel::StyleProps> {
    let style = css_style_of(&|from, id| kernel.resolve_id(from, id), &node.facts());
    with_style_rows(animation_style(kernel, node, style), kernel, node)
}

pub(super) fn animation_style<'a>(
    kernel: &Kernel,
    node: &NodeRef<'_>,
    mut style: std::borrow::Cow<'a, exact_kernel::StyleProps>,
) -> std::borrow::Cow<'a, exact_kernel::StyleProps> {
    if !node.style.animation.0.is_empty() && kernel.awaits_view(node) {
        style.to_mut().animation = kernel.animation_row(node).into();
    }
    style
}

/// `style` with the weight and leading a text style named on `node` gives it
/// (LLP 1115.000 D12.2), and object-position's fallback for a tinted image.
pub(super) fn with_style_rows<'a>(
    mut style: std::borrow::Cow<'a, exact_kernel::StyleProps>,
    kernel: &Kernel,
    node: &NodeRef<'_>,
) -> std::borrow::Cow<'a, exact_kernel::StyleProps> {
    use exact_kernel::StyleId::{FontWeight, LineHeight};
    if let Some(rows) = node.style_given(FontWeight) {
        let style = style.to_mut();
        style.font_weight = rows.font_weight;
        style.mask.set(FontWeight);
    }
    if let Some(rows) = node.style_given(LineHeight) {
        let style = style.to_mut();
        style.line_height = rows.line_height;
        style.mask.set(LineHeight);
    }
    // Invalid object-position resets to center; mask-position would reset to top left.
    if node.node_type == NodeType::Image
        && node.style.mask.has(StyleId::TintColor)
        && node.style.mask.has(StyleId::ObjectPosition)
        && node
            .style
            .object_position
            .try_resolve(&kernel.env_of(node.id))
            .is_none()
    {
        style.to_mut().object_position = Default::default();
    }
    style
}

/// [`css_style`], from a node's facts and its tree's references.
pub fn css_style_of<'a>(
    resolve: Resolve<'_>,
    node: &NodeFacts<'a>,
) -> std::borrow::Cow<'a, exact_kernel::StyleProps> {
    let as_attributes = attribute_rows(node.node_type);
    let url = |p: &Paint| matches!(p, Paint::Url(..));
    let browser_row = semantic::browser_row(node);
    if as_attributes.is_empty()
        && browser_row.is_none()
        && node.node_type != NodeType::Video
        && !url(&node.style.fill)
        && !url(&node.style.stroke)
        && node.style.rare.clip_path.url().is_none()
        && node.style.rare.svg_mask.url().is_none()
        && node.style.filter.is_none()
        && [
            &node.style.marker_start,
            &node.style.marker_mid,
            &node.style.marker_end,
        ]
        .iter()
        .all(|m| m.url().is_none())
    {
        return std::borrow::Cow::Borrowed(node.style);
    }
    let mut style = node.style.clone();
    if node.node_type == NodeType::Video {
        style.object_fit = exact_kernel::object::video_fit(
            style.object_fit,
            style.written.has(StyleId::ObjectFit),
        );
        style.mask.set(StyleId::ObjectFit);
    }
    let mut mask = exact_kernel::StyleMask::EMPTY;
    for row in as_attributes {
        mask.set(row.0);
    }
    if let Some(row) = browser_row {
        mask.set(row);
    }
    style.clear(mask);
    // @ref LLP 1055.000 D10 — a clipPath by the id the page gives it.
    if let Some(target) = style
        .rare
        .clip_path
        .url()
        .and_then(|id| resolve(node.id, id))
    {
        if let Some(c) = exact_kernel::clip::ClipPath::parse(&format!("url(#{})", dom_id(target))) {
            style.rare.clip_path = c;
        }
    }
    // @ref LLP 1055.000 D14 — a filter by the id the page gives it.
    for f in style.filter.0.iter_mut() {
        if let exact_kernel::svg::filter::FilterFn::Url(id) = f {
            if let Some(target) = resolve(node.id, id) {
                *id = dom_id(target).into();
            }
        }
    }
    // @ref LLP 1055.000 D10 — a mask by the id the page gives it.
    if let Some(target) = style
        .rare
        .svg_mask
        .url()
        .and_then(|id| resolve(node.id, id))
    {
        style.rare.svg_mask = exact_kernel::svg::MarkerRef(Some(dom_id(target).into()));
    }
    // @ref LLP 1055.000 D9 — a marker by the id the page gives it.
    let rows = &mut *style.ordinary;
    for marker in [
        &mut rows.marker_start,
        &mut rows.marker_mid,
        &mut rows.marker_end,
    ] {
        if let Some(target) = marker.url().and_then(|id| resolve(node.id, id)) {
            *marker = exact_kernel::svg::MarkerRef(Some(dom_id(target).into()));
        }
    }
    // @ref LLP 1055.000 D3 — a paint server by the id the page gives it.
    for paint in [&mut rows.fill, &mut rows.stroke] {
        if let Paint::Url(id, fallback) = paint {
            if let Some(target) = resolve(node.id, id) {
                *paint = Paint::Url(dom_id(target).into(), *fallback);
            }
        }
    }
    std::borrow::Cow::Owned(style)
}

/// The DOM id of an SVG element named for `view`. Named for its own view it
/// is unique by construction, so forty instances of one component's
/// `id="fade"` are forty ids (LLP 1055.000 D3).
fn dom_id(view: exact_kernel::ViewId) -> String {
    format!("x{view}")
}

pub(super) fn props_for(node: &NodeRef<'_>) -> SortedMap<String, String> {
    props_of(&node.facts())
}

pub(super) fn router_press(props: &mut SortedMap<String, String>, writes: Option<bool>) {
    if let Some(writes) = writes {
        props.insert("data-exact-router-press".into(), writes.to_string());
    } else {
        props.remove("data-exact-router-press");
    }
}

/// [`props_for`], from a node's facts.
pub fn props_of(node: &NodeFacts<'_>) -> SortedMap<String, String> {
    let mut out = SortedMap::new();
    // A live `time` the runner formatted shows that text; its children are
    // the fallback for a host that cannot (docs/reference.md, Live time):
    // they stay views, hidden (index.html).
    if node.props.str(PropId::SemanticTag) == Some("time") && node.props.str(PropId::Text).is_some()
    {
        out.insert("data-time-shown".into(), String::new());
    }
    if node.node_type == NodeType::List {
        out.insert("data-exact-list".into(), String::new());
    }
    // @ref LLP 1104 D8 — shared by live wasm batches, server documents and
    // the JS target's templates. Lowering keeps excluded editors bare.
    if node.node_type == NodeType::TextInput
        && node.style.appearance != exact_kernel::Appearance::None
    {
        out.insert("data-native".into(), String::new());
    }
    // @ref LLP 1116.007 D4 — `appearance: textfield` drops a number input's
    // spin buttons: Firefox reads the CSS, Chrome and Safari need their
    // pseudo-elements told (index.html).
    if node.node_type == NodeType::TextInput
        && node.style.appearance == exact_kernel::Appearance::Textfield
    {
        out.insert("data-exact-textfield".into(), String::new());
    }
    // @ref LLP 1020.002 D5 — a frame's guest may take the screen, as a
    // top-level page may. `*`, not the bare feature: Firefox and WebKit grant
    // `allow="fullscreen"` (the `src` origin) to no opaque sandboxed guest.
    if node.node_type == NodeType::WebView {
        out.insert("allow".into(), "fullscreen *".into());
    }
    if node.style.wrap_flow == exact_kernel::WrapFlow::Both {
        out.insert("data-wrap-flow".into(), "both".into());
    }
    if node.node_type == NodeType::Text
        && !node.is_inline_run()
        && !exact_kernel::control::is_option_node(node.node_type, node.props)
    {
        out.insert("data-exact-text".into(), String::new());
    }
    // A `markup="markdown"` text node paints its source as pieces the page
    // builds into spans (LLP 1045 D3, D4): the same expansion the native
    // hosts measure and paint, as one JSON value, never as HTML. Markdown is
    // a linked capability (LLP 1047 D3): boot admitted this plan only if the
    // artifact links it.
    let markup = (node.node_type == NodeType::Text
        && node.props.str(PropId::Markup) == Some("markdown")
        && !node.is_inline_run())
    .then_some(crate::link::linked().markup)
    .flatten();
    // LLP 1045.000 D2: the faces with their paint as the CSS a pill takes.
    let faces = crate::css::atom_faces(node.props.str(PropId::AtomFaces).unwrap_or(""));
    if let (Some(pieces), Some(source)) = (markup, node.props.str(PropId::Text)) {
        let atoms = node.props.str(PropId::Atoms).unwrap_or("");
        out.insert("markupPieces".into(), pieces(source, atoms, &faces));
    }
    for (id, value) in node.props.iter() {
        if markup.is_some() && id == PropId::Text {
            continue;
        }
        if id == PropId::Editable {
            out.insert(
                "readonly".into(),
                (value == &PropValue::Bool(false)).to_string(),
            );
            continue;
        }
        // @ref LLP 1075.003 §3.3 — the app's words are real attributes.
        if let (PropId::Dataset, PropValue::Str(json)) = (id, value) {
            if let Some(dataset) = crate::link::linked().dataset {
                for (word, value) in dataset(json) {
                    out.insert("data-".to_owned() + &word, value);
                }
            }
            continue;
        }
        if id == PropId::Datetime {
            if let Some(text) = value.as_float().and_then(datetime_text) {
                out.insert("datetime".into(), text);
            }
            continue;
        }
        let text = match value {
            PropValue::Str(_) if id == PropId::AtomFaces => faces.clone(),
            PropValue::Str(s) => s.to_string(),
            PropValue::Bool(b) => b.to_string(),
            PropValue::Int(i) => i.to_string(),
            // LLP 1053.000.000.000 D3: the reserved `-1` is written as `auto`.
            PropValue::Float(f) if id == PropId::GlassGroup && *f == -1.0 => "auto".into(),
            PropValue::Float(f) if matches!(id, PropId::Start | PropId::End) => exact_num::js(*f),
            PropValue::Float(f) => crate::css::num(*f as f32),
        };
        let name = match id {
            // macOS menu hints have no DOM representation.
            PropId::MenuPlacement | PropId::MenuRemove | PropId::MenuKeys => continue,
            PropId::Text => "text",
            PropId::Markup => "markup",
            PropId::Decorations => "data-decorations",
            PropId::DecorationStyles => "data-decoration-styles",
            // LLP 1045.000: a Markdown node's atom kinds, paint and faces.
            PropId::Atoms => "data-atoms",
            PropId::AtomStyles => "data-atom-styles",
            PropId::AtomFaces => "data-atom-faces",
            // LLP 1045 D11: the editor's line directions, read by markup-editor.js.
            PropId::ParagraphDirs => "data-paragraph-dirs",
            PropId::TestId => "data-testid",
            // An image's label is its `alt`: the replaced element's text
            // alternative, shown when it does not load.
            PropId::AccessibilityLabel if node.node_type == NodeType::Image => "alt",
            PropId::AccessibilityLive => "aria-live",
            PropId::AccessibilityBusy => "aria-busy",
            PropId::AccessibilityAtomic => "aria-atomic",
            PropId::Autofocus => "autofocus",
            PropId::AccessibilityLabel => "aria-label",
            PropId::AccessibilityKeyShortcuts => "aria-keyshortcuts",
            PropId::AccessibilityRole => "role",
            PropId::AccessibilityHint => "aria-description",
            PropId::AccessibilityOrientation => "aria-orientation",
            PropId::AccessibilityControls => "aria-controls",
            PropId::AccessibilityActiveDescendant => "aria-activedescendant",
            PropId::AccessibilityHeadingLevel => "aria-level",
            PropId::AccessibilityPosInSet => "aria-posinset",
            PropId::AccessibilitySetSize => "aria-setsize",
            // @ref LLP 1116 D8 — a range role's value, ARIA's own attributes.
            PropId::AccessibilityValueNow => "aria-valuenow",
            PropId::AccessibilityValueMin => "aria-valuemin",
            PropId::AccessibilityValueMax => "aria-valuemax",
            PropId::AccessibilityValueText => "aria-valuetext",
            PropId::Placeholder => "placeholder",
            PropId::Type => "type",
            PropId::InputMode => "inputmode",
            PropId::EnterKeyHint => "enterkeyhint",
            PropId::Autocomplete => "autocomplete",
            PropId::Autocapitalize => "autocapitalize",
            PropId::Autocorrect => "autocorrect",
            PropId::Spellcheck => "spellcheck",
            PropId::WritingSuggestions => "writingsuggestions",
            PropId::Value => "value",
            PropId::ScrollTop => "scrollTop",
            PropId::ScrollLeft => "scrollLeft",
            // This host draws a zoomable scroller at zoom 1 and drops a
            // write; it says so once (`Host::open`, LLP 1057.001.000 §5).
            PropId::ScrollZoom => continue,
            PropId::ScrollFollowEnd => "scrollFollowEnd",
            PropId::ViewportFit => "viewportFit",
            PropId::InteractiveWidget => "interactiveWidget",
            PropId::NavigationKey => "navigationKey",
            PropId::NavigationBack => "navigationBack",
            PropId::NavigationPresentation => "navigationPresentation",
            PropId::NavigationSource => "navigationSource",
            PropId::NavigationSplit => "navigationSplit",
            // @ref LLP 1141.002 D1 — HTML's `rel` on a link or form; a tab's
            // button has none (a search tab is the platform's to present).
            PropId::Rel if node.props.str(PropId::AccessibilityRole) == Some("tab") => continue,
            PropId::Rel => "rel",
            PropId::EstimatedItemWidth => "data-exact-estimated-item-width",
            // LLP 1013.000 D7: the shared-element name the JS target's view
            // transitions pair by.
            PropId::SharedElement => "data-shared-element",
            PropId::Closedby => "closedby",
            PropId::ContextTarget => "contextTarget",
            PropId::ContextMagnify => "contextMagnify",
            PropId::SwipeContent => "swipeContent",
            PropId::SwipeLeading => "swipeLeading",
            PropId::SwipeTrailing => "swipeTrailing",
            PropId::Destructive => "data-destructive",
            PropId::EmojiPicker => "emojiPicker",
            PropId::BackgroundMaterial => "backgroundMaterial",
            // LLP 1053.000.000 D1: written, read by no rule, drawn nowhere.
            PropId::GlassGroup => "glassGroup",
            // Interactive glass, a menu's order and a menu kept open at a pick are UIKit's; a page has none.
            PropId::GlassInteractive
            | PropId::MenuOrder
            | PropId::KeepsMenuPresented
            | PropId::Arrangement => continue,
            // A page has no tip system (LLP 1035.006.000 D4).
            PropId::Tip | PropId::TipMessage | PropId::TipImage | PropId::TipDone => continue,
            PropId::RetainFocus => "retainFocus",
            // tvOS's focus guide; a browser's Tab order is sequential.
            PropId::FocusGuide => continue,
            // The kernel's word from the grouped sheet; the page's sheet has the ink already.
            PropId::GroupedAction => continue,
            // A page cannot style or hide the phone's system bars (LLP 1105 D7).
            PropId::StatusBarStyle | PropId::StatusBarAnimation | PropId::SystemBarsHidden => {
                continue
            }
            // Read by wakelock-glue.js (LLP 1125 D11).
            PropId::Wakelock => "data-exact-wakelock",
            // Read by orientationlock-glue.js (LLP 1133.029 D7).
            PropId::Orientationlock => "data-exact-orientationlock",
            // Native warm OTA replacement hold (LLP 1030.003 D5); the web reloads on navigation.
            PropId::DeliveryHold => continue,
            // Read by the JS target's midi.js (LLP 1125 D8): the inputs, newline-joined.
            PropId::MidiInputs => "data-exact-midiinputs",
            PropId::SwipeIndicator => "swipeIndicator",
            PropId::PanelHref => {
                // The panel command owns activation. The anchor has no browser destination.
                out.get_or_insert_with("tabindex".into(), || "0".into());
                continue;
            }
            PropId::Href if node.props.link().is_none() => continue,
            PropId::Href => "href",
            PropId::Target => "target",
            PropId::Disabled => "disabled",
            PropId::Min => "min",
            PropId::Max => "max",
            PropId::Datetime => "datetime",
            PropId::TimeFormat => "data-time-format",
            PropId::Start => "data-time-start",
            PropId::End => "data-time-end",
            PropId::TextReservation => "data-time-reservation",
            PropId::Step => "step",
            PropId::Inert => "inert",
            PropId::Lang => "lang",
            PropId::ImageSource => "src",
            PropId::Decoding => {
                let word = match value.as_str() {
                    Some(w @ ("sync" | "auto" | "async")) => w,
                    _ => "async",
                };
                out.insert("decoding".into(), word.into());
                continue;
            }
            PropId::Src => "src",
            PropId::Poster => "poster",
            PropId::Autoplay => "autoplay",
            PropId::Controls => "controls",
            PropId::Loop => "loop",
            PropId::Muted => "muted",
            PropId::Preload => "preload",
            PropId::Playsinline => "playsinline",
            PropId::Crossorigin => "crossorigin",
            PropId::Controlslist => "controlslist",
            PropId::Disablepictureinpicture => "disablepictureinpicture",
            PropId::Disableremoteplayback => "disableremoteplayback",
            PropId::Volume => "volume",
            PropId::PlaybackRate => "playbackRate",
            PropId::CurrentTime => "currentTime",
            PropId::Paused => "paused",
            PropId::PlaybackVisibilityThreshold => "playbackVisibilityThreshold",
            PropId::PreservesPitch => "preservesPitch",
            PropId::AllowsPictureInPicturePlayback => "allowsPictureInPicturePlayback",
            PropId::CanStartPictureInPictureAutomaticallyFromInline => {
                "canStartPictureInPictureAutomaticallyFromInline"
            }
            PropId::EntersFullScreenWhenPlaybackBegins => "entersFullScreenWhenPlaybackBegins",
            PropId::ExitsFullScreenWhenPlaybackEnds => "exitsFullScreenWhenPlaybackEnds",
            PropId::ShowsTimecodes => "showsTimecodes",
            PropId::AllowsVideoFrameAnalysis => "allowsVideoFrameAnalysis",
            PropId::RequiresLinearPlayback => "requiresLinearPlayback",
            PropId::PreferredPeakBitRate => "preferredPeakBitRate",
            PropId::PreferredForwardBufferDuration => "preferredForwardBufferDuration",
            PropId::PreferredMaximumResolution => "preferredMaximumResolution",
            PropId::StartsOnFirstEligibleVariant => "startsOnFirstEligibleVariant",
            PropId::AutomaticallyWaitsToMinimizeStalling => "automaticallyWaitsToMinimizeStalling",
            PropId::PreventsDisplaySleepDuringVideoPlayback => {
                "preventsDisplaySleepDuringVideoPlayback"
            }
            // @ref LLP 1098 D6 — the media session's, which media-glue.js reads.
            PropId::MediaTitle => "mediaTitle",
            PropId::MediaArtist => "mediaArtist",
            PropId::MediaAlbum => "mediaAlbum",
            PropId::MediaArtwork => "mediaArtwork",
            PropId::SeekbackwardOffset => "seekbackwardOffset",
            PropId::SeekforwardOffset => "seekforwardOffset",

            PropId::Sandbox => "sandbox",
            // The agent reads the partition from the element. Apple words stay off the DOM
            // (@ref LLP 1020.002 D1, §9).
            PropId::Partition => "partition",
            PropId::AppleAllowsBackForwardNavigationGestures
            | PropId::AppleMagnification
            | PropId::AppleAllowsMagnification
            | PropId::AppleInactiveSchedulingPolicy => continue,
            PropId::SemanticTag => continue,
            PropId::Checked => "checked",
            // A radio's group (x2apps survey #2): the browser's own exclusivity and arrows.
            PropId::Name => "name",
            PropId::Rows => "rows",
            PropId::Maxlength => "maxlength",
            // A file input's own attributes (LLP 1069.002 D1), so the
            // browser's picker takes the types and the count (gallery F6).
            PropId::Accept => "accept",
            PropId::Multiple => "multiple",
            // The Popover API by identity (LLP 1021 D5): the browser owns
            // the top layer, light dismiss, and Escape once these land on
            // the real elements.
            PropId::Id => "id",
            PropId::Popover => "popover",
            PropId::Popovertarget => "popovertarget",
            PropId::Popovertargetaction => "popovertargetaction",
            // LLP 1021 §5.1: the context menu's popover and its preview row,
            // which the glue opens on `contextmenu` (glue.js).
            PropId::ContextPopover => "contextpopover",
            PropId::ContextPreview => "data-context-preview",
            PropId::Commandfor => "commandfor",
            PropId::Command => "command",
            PropId::AccessibilityChecked => "aria-checked",
            PropId::AccessibilitySelected => "aria-selected",
            PropId::AccessibilityExpanded => "aria-expanded",
            PropId::AccessibilityPressed => "aria-pressed",
            PropId::AccessibilityDisabled => "aria-disabled",
            PropId::AccessibilityModal => "aria-modal",
            PropId::AccessibilityElementsHidden => "aria-hidden",
            PropId::AccessibilityInvalid => "aria-invalid",
            PropId::AccessibilityDescribedBy => "aria-describedby",
            PropId::AccessibilityLabelledBy => "aria-labelledby",
            PropId::AccessibilityActions => "aria-actions",
            // The browser owns focusability (LLP 1088 D7.3).
            PropId::TabIndex => "tabindex",
            PropId::AccessibilityRequired => "aria-required",
            PropId::AccessibilityHasPopup => "aria-haspopup",
            PropId::AccessibilityCurrent => "aria-current",
            PropId::AccessibilitySort => "aria-sort",
            // @ref LLP 1153 D7 — a table cell's own attributes.
            PropId::ColSpan => "colspan",
            PropId::RowSpan => "rowspan",
            PropId::Scope => "scope",
            // HTML's global `title`: the browser's own tooltip (studio diary R24).
            PropId::Title => "title",
            // SVG 2 attributes by their exact (case-sensitive) names (LLP 1055 D1).
            PropId::ViewBox => "viewBox",
            PropId::PreserveAspectRatio => "preserveAspectRatio",
            PropId::Points => "points",
            PropId::D => "d",
            PropId::PathLength => "pathLength",
            PropId::X1 => "x1",
            PropId::Y1 => "y1",
            PropId::X2 => "x2",
            PropId::Y2 => "y2",
            PropId::Fx => "fx",
            PropId::Fy => "fy",
            PropId::Fr => "fr",
            PropId::GradientUnits => "gradientUnits",
            PropId::GradientTransform => "gradientTransform",
            PropId::SpreadMethod => "spreadMethod",
            PropId::Offset => "offset",
            PropId::ClipPathUnits => "clipPathUnits",
            PropId::MarkerWidth => "markerWidth",
            PropId::MarkerHeight => "markerHeight",
            PropId::RefX => "refX",
            PropId::RefY => "refY",
            PropId::Orient => "orient",
            PropId::MarkerUnits => "markerUnits",
            PropId::MaskUnits => "maskUnits",
            PropId::MaskContentUnits => "maskContentUnits",
            PropId::PatternUnits => "patternUnits",
            PropId::PatternContentUnits => "patternContentUnits",
            PropId::PatternTransform => "patternTransform",
            PropId::TextX => "x",
            PropId::TextY => "y",
            PropId::TextDx => "dx",
            PropId::TextDy => "dy",
            // @ref LLP 1055.000 D14 — a primitive's attributes by their SVG
            // names; `fe` is the tag itself.
            PropId::Fe => continue,
            PropId::FeDx => "dx",
            PropId::FeDy => "dy",
            PropId::FeScale => "scale",
            PropId::FeRadius => "radius",
            PropId::FeOrder => "order",
            PropId::LightX => "x",
            PropId::LightY => "y",
            PropId::LightZ => "z",
            PropId::ButtonStyle => "data-button-style",
            // @ref LLP 1094.000 D6 — the browser's drag; `drag-out.js` fills it.
            PropId::Draggable => "draggable",
            other if matches!(node.node_type, NodeType::SvgFe | NodeType::SvgFilter) => {
                other.name()
            }
            other => {
                // Every other prop rides as `data-<name>` so nothing is lost.
                // Schema names are ASCII (`prop_names_are_ascii`), so ASCII
                // lowering is the whole lowering and links no Unicode tables.
                out.insert(format!("data-{}", other.name().to_ascii_lowercase()), text);
                continue;
            }
        };
        out.insert(name.to_string(), text);
    }
    if node.node_type.scrolls_by_default() {
        out.insert("data-scroll".into(), "true".into());
    }
    if matches!(element(node), "select" | "progress") {
        // A `<select>` and a `<progress>` are their own kinds; `type` is not an attribute.
        out.remove("type");
    } else if is_progress(node) {
        out.remove("type"); // The base sheet draws the ring from this mark.
        out.insert("data-exact-progress".into(), String::new());
    } else if node.node_type == NodeType::Control {
        out.get_or_insert_with("type".into(), || "checkbox".into());
        // @ref LLP 1069.001 D1 — WebKit's `switch`, else drawn by index.html (LLP 1116 D1).
        if node.props.str(PropId::AccessibilityRole) == Some("switch") {
            out.insert("switch".into(), String::new());
            if node.style.appearance == exact_kernel::Appearance::Auto {
                out.insert("data-exact-switch".into(), String::new());
            }
        }
        // LLP 1116.001 D1: a date, time or local date-time control takes the
        // page's field look (index.html) while its appearance is the platform's.
        if node.style.appearance == exact_kernel::Appearance::Auto
            && matches!(
                exact_kernel::ControlKind::of(node.node_type, node.props),
                Some(
                    exact_kernel::ControlKind::Date
                        | exact_kernel::ControlKind::Time
                        | exact_kernel::ControlKind::DateTimeLocal
                )
            )
        {
            out.insert("data-exact-field".into(), String::new());
        }
    }
    // @ref LLP 1116.009 D4 — a sheet's bar centres its title (index.html) unless the
    // author flows its items: a header whose author wrote `justify-content` is named,
    // as D2's bit names a written row to the neutral look's sheet below. So is one
    // whose author wrote `appearance: none`, which keeps its authored bar
    // (LLP 1075.003 §9.10): iOS makes no bar of it, nor does navigation.js.
    if element(node) == "header" {
        let written = &node.style.written;
        let said: Vec<&str> = [
            (
                written.has(exact_kernel::StyleId::JustifyContent),
                "justify-content",
            ),
            (
                written.has(exact_kernel::StyleId::Appearance)
                    && node.style.appearance == exact_kernel::Appearance::None,
                "appearance",
            ),
        ]
        .into_iter()
        .filter_map(|(on, word)| on.then_some(word))
        .collect();
        if !said.is_empty() {
            out.insert("data-exact-said".into(), said.join(" "));
        }
    }
    // @ref LLP 1115.000 D4 part B — the neutral sheet draws these marks
    // itself (neutral.css), and reads here what CSS cannot say. A checkbox,
    // radio, range or file control whose appearance is the platform's is
    // marked, as a switch and a date field are above: `appearance="none"`
    // hands the box to the author. And a row the author wrote where the
    // sheet would draw over an inherited or implied one (D2's bit) is named:
    // a spinner's own `color`, a grouped list's own ground, and a button's
    // fill, which hovers in its own ink (LLP 1129 D1; a fill computed at run
    // time is not seen here).
    use exact_kernel::{ControlKind, StyleId};
    let kind = ControlKind::of(node.node_type, node.props);
    if node.style.appearance == exact_kernel::Appearance::Auto
        && matches!(
            kind,
            Some(
                ControlKind::Checkbox | ControlKind::Radio | ControlKind::Range | ControlKind::File
            )
        )
    {
        out.insert("data-exact-control".into(), String::new());
    }
    let said = match kind {
        Some(ControlKind::Progress) => Some((StyleId::TextColor, "color")),
        _ if node.props.get(PropId::ListStyle).is_some() => {
            Some((StyleId::BackgroundColor, "background-color"))
        }
        _ if element(node) == "button"
            && node.node_type == NodeType::Pressable
            && (node.style.background_color)
                .is_some_and(|c| c.resolve(false).a() != 0 || c.resolve(true).a() != 0) =>
        {
            Some((StyleId::BackgroundColor, "background-color"))
        }
        _ => None,
    };
    if let Some((_, name)) = said.filter(|(id, _)| node.style.written.has(*id)) {
        out.insert("data-exact-said".into(), name.into());
    }
    // @ref LLP 1115.000 D16 — a box whose author wrote its top or its
    // bottom edge (a width or a style, `none` included) has drawn its
    // own separator there, or said it has none: where it is a list's
    // row the sheet draws no line of its own at that edge. It is told
    // by its own rows, since a node here does not know what holds it.
    if matches!(
        node.node_type,
        NodeType::View | NodeType::Pressable | NodeType::ScrollView | NodeType::Text
    ) {
        for (width, line, word) in [
            (
                StyleId::BorderWidthTop,
                StyleId::BorderStyleTop,
                "border-top",
            ),
            (
                StyleId::BorderWidthBottom,
                StyleId::BorderStyleBottom,
                "border-bottom",
            ),
            // A grouped row's own background image is where the sheet draws
            // its separator (LLP 1084 D7).
            (
                StyleId::BackgroundImage,
                StyleId::BackgroundImage,
                "background-image",
            ),
        ] {
            let channel = width == StyleId::BackgroundImage;
            if channel && node.props.bool(PropId::GroupedRowSeparator) != Some(true) {
                continue;
            }
            if node.style.written.has(width) || node.style.written.has(line) {
                let words = match out.get("data-exact-said") {
                    Some(said) if !said.is_empty() => format!("{said} {word}"),
                    _ => word.to_string(),
                };
                out.insert("data-exact-said".into(), words);
            }
        }
    }
    if is_native_button(node.node_type, node.props) {
        let said: Vec<&str> = button_size_words(node.style.written).collect();
        if !said.is_empty() {
            out.insert("data-exact-said".into(), said.join(" "));
        }
    }
    // A select's height is its line height (index.html): one whose author wrote its height is
    // that box, which the sheet fills at the normal leading, so its text is not cut below.
    if kind == Some(ControlKind::Select)
        && node.props.bool(PropId::Multiple) != Some(true)
        && node.style.written.has(StyleId::Height)
    {
        let words = match out.get("data-exact-said") {
            Some(said) if !said.is_empty() => format!("{said} height"),
            _ => "height".to_string(),
        };
        out.insert("data-exact-said".into(), words);
    }
    // A tablist says what of its own style keeps it from being its root's tab bar: a
    // position its author wrote that takes it out of the flow, or a direction that is
    // no row (tab-bar.js `place`). Before the runtime places that bar, the sheet finds
    // it by the page's structure (neutral.css), which says neither. A JS build sees
    // only a literal value here.
    if node.props.str(PropId::AccessibilityRole) == Some("tablist") {
        use exact_kernel::FlexDirection::{Column, ColumnReverse};
        let positioned = node.style.written.has(StyleId::PositionType)
            && node.style.position_type.is_out_of_flow();
        let turned = matches!(node.style.flex_direction, Column | ColumnReverse);
        for (_, word) in [(positioned, "position"), (turned, "flex-direction")]
            .into_iter()
            .filter(|(on, _)| *on)
        {
            let words = match out.get("data-exact-said") {
                Some(said) if !said.is_empty() => format!("{said} {word}"),
                _ => word.to_string(),
            };
            out.insert("data-exact-said".into(), words);
        }
    }
    // @ref LLP 1075.003 §9.10 — what else its author wrote `appearance: none`
    // on says so too: in a route's header it is no bar item (navigation.js),
    // as iOS projects none of it, and a Back control so written is the
    // route's Back, with none of the bar's beside it.
    if element(node) != "header"
        && node.style.written.has(exact_kernel::StyleId::Appearance)
        && node.style.appearance == exact_kernel::Appearance::None
    {
        let words = match out.get("data-exact-said") {
            Some(said) if !said.is_empty() => format!("{said} appearance"),
            _ => "appearance".to_string(),
        };
        out.insert("data-exact-said".into(), words);
    }
    // A `<button>` submits a form unless it says otherwise; a `button` never does.
    if element(node) == "button" {
        out.get_or_insert_with("type".into(), || "button".into());
    }
    // A native button's look, its default named too (LLP 1069.011 D8).
    if is_native_button(node.node_type, node.props) {
        out.get_or_insert_with("data-button-style".into(), || "bordered".into());
        out.insert("data-native".into(), String::new());
    }
    if node.node_type == NodeType::Image {
        symbol::image_marks(&mut out, node);
    }
    semantic::popover_insets(&mut out, node);
    // A link to an absolute URL leaves the app, as natively (the system
    // browser): a new browsing context, unless the author named a `target`
    // (chat F11, hn-reader F3). `external` marks the default, which the JS
    // target's runtime recomputes as a bound `href` changes (links.js).
    // The tokens a new browsing context needs join the author's `rel`
    // (`noreferrer`, say), which keeps its own (LLP 1141.002 D1).
    if element(node) == "a" {
        let need: &[&str] = match out.get("target").map(String::as_str) {
            Some(t) if t.eq_ignore_ascii_case("_blank") => &["noopener"],
            Some(_) => &[],
            None if out.get("href").is_some_and(|h| leaves_app(h)) => {
                out.insert("target".into(), "_blank".into());
                &["external", "noopener"]
            }
            None => &[],
        };
        if !need.is_empty() {
            let rel = link_rel(out.get("rel").map(String::as_str), need);
            out.insert("rel".into(), rel);
        }
    }
    // A role the element already has natively is left off (ARIA in HTML:
    // authors should not restate it). Its accessibility is the element's own.
    let implicit =
        super::roles::implicit_role(element(node), |name| out.get(name).map(String::as_str));
    if implicit.is_some() && out.get("role").map(String::as_str) == implicit {
        out.remove("role");
    }
    out
}
#[cfg(test)]
#[path = "element_name_tests.rs"]
mod name_tests;

impl<D: exact_runner::DataSource> super::Host<D> {
    pub(super) fn reveal_animations(
        &mut self,
        receipt: &exact_kernel::CommitReceipt,
        batch: &mut super::Batch,
    ) {
        let kernel = self.runner.kernel();
        let mut pending: Vec<_> = receipt
            .revealed
            .iter()
            .filter_map(|key| kernel.node_by_key(*key).map(|n| n.id))
            .collect();
        let mut changed = std::collections::BTreeSet::new();
        while let Some(id) = pending.pop() {
            let Some(node) = kernel.node(id) else {
                continue;
            };
            if !node.style.animation.0.is_empty()
                && node.style.rare.animation_trigger == exact_kernel::AnimationTrigger::View
            {
                changed.insert(id);
            }
            pending.extend(node.children());
        }
        for id in changed {
            self.update(id, batch);
        }
    }

    /// A view's CSS as the page has it: the rows, the host's additions, a
    /// folded text's (LLP 1007.001) and its paint isolation.
    pub(crate) fn view_css(&self, node: &exact_kernel::NodeRef<'_>) -> String {
        let kernel = self.runner.kernel();
        let m = self.mirror.get(&node.id);
        let (css, _) = crate::css::css_text(&css_style(kernel, node), &self.font_names);
        let css = host_css(
            kernel,
            node,
            css,
            tag_for(node, m.is_some_and(|m| m.in_button)),
        );
        let css = folded_css(kernel, node, css, m.is_some_and(|m| m.handled));
        let handled = |c| self.mirror.get(&c).is_some_and(|m| m.handled);
        let css = blocks(css, holds_folded(kernel, node, &handled), &node.facts());
        self.paint_css(node, css)
    }

    /// Refresh isolation in newly computed or server-cached CSS. An authored
    /// `isolate` keeps its value; required isolation overrides authored `auto`.
    pub(super) fn paint_css(&self, node: &NodeRef<'_>, css: String) -> String {
        if node.style.mask.has(StyleId::Isolation) && !self.layers.isolated(node.id) {
            return css;
        }
        let css = css
            .split_inclusive(';')
            .filter(|row| !row.starts_with("isolation:"))
            .collect();
        super::layers::with_isolation(css, self.layers.isolated(node.id))
    }

    /// Refresh child dependencies: text folds (LLP 1007.001), button metrics
    /// and a progress's or canvas's width in block flow.
    pub(super) fn refold(
        &mut self,
        id: exact_kernel::ViewId,
        batch: &mut crate::batch::Batch,
        visited: &mut exact_kernel::id::IdSet<exact_kernel::ViewId>,
    ) {
        let kernel = self.runner.kernel();
        let children = kernel.node(id).map(|n| n.children()).unwrap_or_default();
        // A button's fold reads its parent's rows ([`content_tall`]): a
        // button child is refolded, and so is the one text it holds.
        let held = |c: &exact_kernel::ViewId| {
            let n = kernel
                .node(*c)
                .filter(|n| n.node_type == NodeType::Pressable)?;
            let t = n.children();
            (t.len() == 1).then(|| t[0])
        };
        let texts: Vec<_> = children.iter().filter_map(held).collect();
        for child in std::iter::once(id).chain(children).chain(texts) {
            let Some(node) = kernel.node(child) else {
                continue;
            };
            if child != id
                && !matches!(node.node_type, NodeType::Text | NodeType::Pressable)
                && !is_progress(&node.facts())
                && node.node_type != NodeType::Canvas
            {
                continue;
            }
            // A changed text or button also occurs in its parent's visit.
            // All visits read the final tree and the same handler metadata.
            if !visited.insert(child) {
                continue;
            }
            let css = self.view_css(&node);
            if let Some(m) = self.mirror.get_mut(&child).filter(|m| m.css != css) {
                batch.style(child, &css);
                m.css = css;
            }
        }
    }
}
#[cfg(test)]
#[path = "element_tests.rs"]
mod dataset_tests;

fn datetime_text(n: f64) -> Option<String> {
    if !exact_kernel::time::instant(n) {
        return None;
    }
    let n = n.trunc();
    let (year, month, day) = exact_num::date::civil((n / 86_400_000.0).floor() as i64);
    let ms = n.rem_euclid(86_400_000.0) as u64;
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    ))
}
