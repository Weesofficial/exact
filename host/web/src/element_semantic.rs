//! The HTML element a node's `semanticTag` names, where it names one: the
//! landmarks, `time`, `dialog`, `hr`, and HTML's table and description list;
//! and what data can give a node, beside what its literal props and styles do:
//! its tag, and the attributes element.rs `props_of` derives.

use exact_kernel::{NodeFacts, NodeType, PropId, PropList, StyleId};
use exact_plan::EventKind;

/// Whether the page writes `tabindex="0"` on a `tag` element for its
/// handlers: one that hears the focus, a key, a press or the clipboard takes
/// the focus, unless the browser focuses its tag already. The first root
/// hears a key and the clipboard with nothing focused (the runtimes'
/// `atBody`), so those handlers alone make it no stop: as one it would take
/// the focus at every click on the page's text, and Tab would start over
/// from it. An authored `tabindex` decides before this (LLP 1088 D7.3).
pub fn tab_stop(tag: &str, first_root: bool, hears: &[EventKind]) -> bool {
    use EventKind::*;
    !matches!(
        tag,
        "input" | "button" | "select" | "textarea" | "a" | "summary"
    ) && hears.iter().any(|kind| match kind {
        Focus | Blur | Press => true,
        Key | Keyup | Copy | Cut | Paste => !first_root,
        _ => false,
    })
}

/// An image's `decoding` attribute (LLP 1145 D6): the keyword the author wrote, and `async`
/// when none is written or the word is not one HTML defines.
pub fn image_decoding(written: Option<&str>) -> &'static str {
    match written {
        Some("sync") => "sync",
        Some("auto") => "auto",
        _ => "async",
    }
}

/// The layout row whose presentation belongs to the HTML element. An option
/// remains visible in its native menu (LLP 1069.001 D2). A modal dialog's
/// position that only lowering implied (LLP 1074 T1) is the browser's, and
/// a popover's is written by [`popover_position`].
pub(super) fn browser_row(node: &NodeFacts<'_>) -> Option<StyleId> {
    if exact_kernel::control::is_option_node(node.node_type, node.props) {
        Some(StyleId::Display)
    } else if node.node_type == exact_kernel::NodeType::List
        && node.props.bool(PropId::Virtualized) == Some(true)
    {
        // Safe end alignment on virtualized lists is realized by underflow
        // slack, never raw CSS `align-content` (which is unsafe on overflow).
        Some(StyleId::AlignContent)
    } else if (node.props.str(PropId::SemanticTag) == Some("dialog")
        || node.props.str(PropId::Popover).is_some())
        && node.style.mask.has(StyleId::PositionType)
        && !node.style.written.has(StyleId::PositionType)
    {
        Some(StyleId::PositionType)
    } else {
        None
    }
}

/// A popover's `position: relative` that only lowering implied (LLP 1074 T1).
/// It is the box's while the popover is closed, as a sheet that lays the
/// closed box out expects. Open, the shell's sheet gives
/// `--exact-popover-position` the browser's `fixed` (index.html): in the top
/// layer `relative` computes to `absolute` in the initial containing block,
/// which scrolls with the page
/// (https://drafts.csswg.org/css-position-4/#top-styling), and the kernel
/// lays an open popover out in the viewport (LLP 1021, "Flip fallbacks").
const POPOVER_POSITION: &str = "position:var(--exact-popover-position,relative);";

/// Appends [`POPOVER_POSITION`] for a popover whose position is implied.
pub(super) fn popover_position(node: &NodeFacts<'_>, css: &mut String) {
    if node.props.str(PropId::Popover).is_some()
        && node.style.position_type == exact_kernel::PositionType::Relative
        && browser_row(node) == Some(StyleId::PositionType)
    {
        css.push_str(POPOVER_POSITION);
    }
}

/// The `position: relative` the host gives a box that has none, as a
/// popover's where the node is one.
pub(super) fn host_position(node: &NodeFacts<'_>) -> &'static str {
    if node.props.str(PropId::Popover).is_some() {
        POPOVER_POSITION
    } else {
        "position:relative;"
    }
}

/// `css` with a box's `position: relative` written as a popover's. The JS
/// target's static tree holds no bound `popover`, so the emitter asks for a
/// node that binds one and whose position is implied.
pub fn as_popover_position(css: &str) -> String {
    css.split_inclusive(';')
        .map(|d| match d {
            "position:relative;" => POPOVER_POSITION,
            d => d,
        })
        .collect()
}

/// The sides a popover's author wrote an inset on, as `data-exact-inset`.
/// The page's placement reads its insets before it opens (popover.js
/// `insetAt`), and a box its sheet lays out by then has used values on every
/// side, in a class's rows too.
pub(super) fn popover_insets(
    out: &mut exact_kernel::SortedMap<String, String>,
    node: &NodeFacts<'_>,
) {
    if node.props.str(PropId::Popover).is_none() {
        return;
    }
    let sides = [
        (StyleId::Left, "left"),
        (StyleId::Top, "top"),
        (StyleId::Right, "right"),
        (StyleId::Bottom, "bottom"),
    ];
    let said: Vec<&str> = sides
        .iter()
        .filter(|(id, _)| node.style.mask.has(*id))
        .map(|(_, name)| *name)
        .collect();
    if !said.is_empty() {
        out.insert("data-exact-inset".into(), said.join(" "));
    }
}

/// The tags element.rs `element` can give a node of type `node_type` as data
/// sets `prop`, where `prop` decides the tag, and none where it does not. The
/// page's sheet keeps the rules for every possible tag (exact-web-js `style::bound_tokens`,
/// LLP 1047.003 D1). A change to `element` changes this list with it.
pub fn tags_by_data(node_type: NodeType, prop: PropId) -> Vec<&'static str> {
    match (node_type, prop) {
        (NodeType::Pressable, PropId::Href | PropId::PanelHref) => vec!["a", "button"],
        (NodeType::Text, PropId::Href) => vec!["a", "span"],
        (NodeType::Text, PropId::AccessibilityRole | PropId::AccessibilityHeadingLevel) => {
            vec!["h1", "h2", "h3", "h4", "h5", "h6", "div"]
        }
        (NodeType::Control, PropId::Value | PropId::Start | PropId::End) => vec!["progress", "div"],
        (_, PropId::SemanticTag) => PropList::SEMANTIC_ELEMENTS
            .iter()
            .copied()
            .chain(["textarea", "audio", "div"])
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether HTML's UA sheet makes the element `tag` names something other
/// than a block (`table-cell`, `table-caption`): a box that holds a folded
/// text keeps that display, where a `div` is made a block (`blocks`).
pub(super) fn not_block(tag: &str) -> bool {
    matches!(
        tag,
        "li" | "table" | "caption" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td"
    )
}

/// The attributes element.rs `props_of` can derive for a node of type
/// `node_type` from its props and styles, beyond the one a prop names for
/// itself (`role`, `aria-checked`). Where data sets a prop or a style, the JS
/// target's compiled module writes the node's attributes from its literal
/// rows alone and the Rust renderer from the data's, so its page's sheet keeps
/// the rules of each (exact-web-js `style::bound_tokens`, LLP 1047.003 D1).
/// A test in `element_tests.rs` fails when `props_of` writes, by name, an
/// attribute this list lacks.
pub fn attributes_by_data(node_type: NodeType) -> Vec<&'static str> {
    let mut names = vec![
        "allow",
        "data-exact-inset",
        "data-exact-list",
        "data-exact-said",
        "data-exact-text",
        "data-scroll",
        "data-time-shown",
        "data-wrap-flow",
        "datetime",
        "markupPieces",
        "readonly",
        "rel",
        "target",
        "type",
    ];
    names.extend(match node_type {
        NodeType::Pressable => &["tabindex"][..],
        NodeType::Control => &[
            "data-button-style",
            "data-exact-control",
            "data-exact-field",
            "data-exact-progress",
            "data-exact-switch",
            "data-native",
            "switch",
        ][..],
        NodeType::TextInput => &["data-exact-textfield", "data-native"],
        NodeType::Image => &[
            "alt",
            "crossorigin",
            "decoding",
            "data-exact-tinted",
            "data-symbol-evenodd",
            "data-symbol-file",
            "data-symbol-fill",
            "data-symbol-mirror",
            "data-symbol-nonzero",
            "data-symbol-path",
            "data-symbol-sized",
            "data-symbol-source",
            "data-symbol-viewbox",
            "src",
        ],
        _ => &[],
    });
    names
}
