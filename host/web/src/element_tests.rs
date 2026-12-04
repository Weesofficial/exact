//! `props_of`, `tag_of` and `host_css_of` on single nodes: what the DOM is told.

use exact_kernel::{NodeFacts, NodeType, PropId, PropKind, PropList, PropValue, StyleProps};

fn written(
    node_type: NodeType,
    prop: PropId,
    value: PropValue,
) -> super::SortedMap<String, String> {
    written_props(node_type, &[(prop, value)])
}

fn written_props(
    node_type: NodeType,
    values: &[(PropId, PropValue)],
) -> super::SortedMap<String, String> {
    let style = StyleProps::default();
    let mut props = PropList::new();
    for (prop, value) in values {
        props.set(*prop, value.clone());
    }
    super::props_of(&NodeFacts {
        id: 1,
        node_type,
        style: &style,
        props: &props,
        is_root: false,
        inline_run: false,
        symbol_color: false,
        has_looks: false,
    })
}

/// An SVG filter primitive's own prop: the compiler sets it only on an
/// `fe*` or `filter` element, which writes it under its own name.
fn svg_only(prop: PropId) -> bool {
    let name = prop.name();
    name.starts_with("pointsAt")
        || name.starts_with("specular")
        || name.ends_with("ChannelSelector")
        || matches!(
            name,
            "amplitude"
                | "azimuth"
                | "baseFrequency"
                | "bias"
                | "diffuseConstant"
                | "divisor"
                | "edgeMode"
                | "elevation"
                | "exponent"
                | "filterUnits"
                | "in"
                | "in2"
                | "intercept"
                | "k1"
                | "k2"
                | "k3"
                | "k4"
                | "kernelMatrix"
                | "limitingConeAngle"
                | "mode"
                | "numOctaves"
                | "operator"
                | "feOrder"
                | "preserveAlpha"
                | "primitiveUnits"
                | "result"
                | "seed"
                | "slope"
                | "stdDeviation"
                | "stitchTiles"
                | "surfaceScale"
                | "tableValues"
                | "targetX"
                | "targetY"
                | "values"
        )
}

/// LLP 1116 D8: a determinate progress is HTML's own `<progress>`, which
/// the browser draws and sizes: its `value` and `max` the attributes, its
/// role implicit, no `type`, and none of the ring's box.
#[test]
fn a_progress_with_a_value_is_htmls_progress_element() {
    let style = StyleProps::default();
    let mut props = PropList::default();
    for (prop, value) in [
        (PropId::Type, "progress"),
        (PropId::AccessibilityRole, "progressbar"),
        (PropId::Value, "0.25"),
        (PropId::Max, "1"),
        (PropId::AccessibilityLabel, "Water"),
    ] {
        props.set(prop, PropValue::Str(value.into()));
    }
    let facts = NodeFacts {
        id: 1,
        node_type: NodeType::Control,
        style: &style,
        props: &props,
        is_root: false,
        inline_run: false,
        symbol_color: false,
        has_looks: false,
    };
    assert_eq!(super::tag_of(&facts, false), "progress");
    assert_eq!(
        super::tag_of(&facts, true),
        "progress",
        "phrasing in a button"
    );
    let out = super::props_of(&facts);
    let get = |k: &str| out.get(k).map(String::as_str);
    assert_eq!(get("value"), Some("0.25"));
    assert_eq!(get("max"), Some("1"));
    assert_eq!(get("aria-label"), Some("Water"));
    for gone in ["role", "type", "aria-busy", "data-exact-progress"] {
        assert_eq!(get(gone), None, "{gone}: {out:?}");
    }
    let css = super::host_css_of(&facts, None, String::new(), "progress");
    assert!(!css.contains("contain"), "the browser's box: {css}");
    // The page draws its bar (LLP 1116.003; tests/document.test.mjs), and
    // gives the element the intrinsic size the kernel measures, `10em` by
    // `1em`, and no automatic minimum (LLP 1115.000 D10.2).
    assert!(include_str!("../index.html").contains(
        "progress { display: block; appearance: none; border: none; background: none; contain: size; contain-intrinsic-size: 10em 1em; min-width: 0; }"
    ));
}

/// LLP 1069.001, amended 2026-10-07: an indeterminate progress is a box
/// the base sheet draws a ring in (HTML's own draws a bar), ARIA's role
/// and busy state its attributes, sized as the kernel's 20 × 20 leaf.
#[test]
fn a_progress_is_a_busy_progressbar_box_the_page_draws_a_ring_in() {
    let style = StyleProps::default();
    let mut props = PropList::default();
    props.set(PropId::Type, PropValue::Str("progress".into()));
    props.set(
        PropId::AccessibilityRole,
        PropValue::Str("progressbar".into()),
    );
    props.set(PropId::AccessibilityBusy, PropValue::Bool(true));
    let facts = NodeFacts {
        id: 1,
        node_type: NodeType::Control,
        style: &style,
        props: &props,
        is_root: false,
        inline_run: false,
        symbol_color: false,
        has_looks: false,
    };
    assert_eq!(super::tag_of(&facts, false), "div");
    assert_eq!(super::tag_of(&facts, true), "span", "in a button");
    let out = super::props_of(&facts);
    let get = |k: &str| out.get(k).map(String::as_str);
    assert_eq!(get("role"), Some("progressbar"));
    assert_eq!(get("aria-busy"), Some("true"));
    assert_eq!(get("data-exact-progress"), Some(""));
    assert_eq!(get("type"), None, "{out:?}");
    let css = super::host_css_of(&facts, None, String::new(), "div");
    assert!(
        css.contains("container-type:size;contain-intrinsic-size:20px 20px;display:grid;"),
        "{css}"
    );
    assert!(css.contains("justify-self:start;"), "a block's: {css}");
    // A hidden one stays hidden: its grid is not written over `none`.
    let hidden_style = StyleProps::default().with_rows(|rows| {
        rows.display = exact_kernel::Display::None;
    });
    let hidden = NodeFacts {
        style: &hidden_style,
        ..facts
    };
    let css = super::host_css_of(&hidden, None, String::new(), "div");
    assert!(!css.contains("display:grid"), "{css}");
    // In a grid or a flex container it stretches as the kernel's does.
    for display in [exact_kernel::Display::Grid, exact_kernel::Display::Flex] {
        let grid = StyleProps::default().with_rows(|rows| {
            rows.display = display;
        });
        let parent = NodeFacts {
            id: 2,
            node_type: NodeType::View,
            style: &grid,
            props: &PropList::default(),
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        };
        let css = super::host_css_of(&facts, Some(&parent), String::new(), "div");
        assert!(!css.contains("justify-self"), "{display:?}: {css}");
    }
    assert!(include_str!("../index.html").contains("[data-exact-progress]::before"));
}

/// An aligning block parent's `justify-items` applies to progress in flow and
/// to canvases both in flow and absolutely positioned with automatic insets.
#[test]
fn a_progress_or_canvas_follows_the_parents_justify_items() {
    use exact_kernel::{PositionType, StyleId, StyleValue};
    let mut props = PropList::default();
    props.set(PropId::Type, PropValue::Str("progress".into()));
    let (parent_props, empty) = (PropList::default(), PropList::default());
    for (items, forced) in [
        ("normal", true),
        ("stretch", true),
        ("start", false),
        ("center", false),
        ("end", false),
    ] {
        let mut parent_style = StyleProps::default();
        parent_style
            .set_dynamic(StyleId::Display, &StyleValue::Text("block".into()))
            .unwrap();
        parent_style
            .set_dynamic(StyleId::JustifyItems, &StyleValue::Text(items.into()))
            .unwrap();
        let parent = NodeFacts {
            id: 2,
            node_type: NodeType::View,
            style: &parent_style,
            props: &parent_props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        };
        for (kind, props, tag, position_type) in [
            (NodeType::Control, &props, "div", PositionType::Static),
            (NodeType::Canvas, &empty, "canvas", PositionType::Static),
            (NodeType::Canvas, &empty, "canvas", PositionType::Absolute),
        ] {
            let style = StyleProps::default().with_rows(|rows| {
                rows.position_type = position_type;
            });
            let node = NodeFacts {
                id: 1,
                node_type: kind,
                style: &style,
                props,
                is_root: false,
                inline_run: false,
                symbol_color: false,
                has_looks: false,
            };
            let css = super::host_css_of(&node, Some(&parent), String::new(), tag);
            assert_eq!(
                css.contains("justify-self:start;"),
                forced,
                "{tag} {position_type:?} under justify-items {items}: {css}"
            );
        }
    }
}

/// LLP 1116.001 D1: a date, time or local date-time control is marked for
/// the page's field look while its appearance is the platform's; the
/// author's `appearance: none`, and every other control, is not.
#[test]
fn a_date_or_time_control_takes_the_field_look_unless_the_author_has_it() {
    let marked = |ty: &str, appearance| {
        let style = StyleProps::default().with_rows(|rows| {
            rows.appearance = appearance;
        });
        let mut props = PropList::default();
        props.set(PropId::Type, PropValue::Str(ty.into()));
        super::props_of(&NodeFacts {
            id: 1,
            node_type: NodeType::Control,
            style: &style,
            props: &props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        })
        .contains_key("data-exact-field")
    };
    use exact_kernel::Appearance::{Auto, None};
    for ty in ["date", "time", "datetime-local"] {
        assert!(marked(ty, Auto), "{ty}");
        assert!(!marked(ty, None), "{ty}, appearance none");
    }
    for ty in ["checkbox", "range", "file", "select"] {
        assert!(!marked(ty, Auto), "{ty}");
    }
    assert!(include_str!("../index.html").contains("input[data-exact-field]"));
}

/// LLP 1116.007 D4: a text field whose appearance is `textfield` is still the
/// platform's field (`data-native`) and is marked for the page to take a
/// number input's spin buttons off; `auto` and `none` are not.
#[test]
fn a_textfield_appearance_is_native_and_marked_for_the_page() {
    let marks = |appearance| {
        let style = StyleProps::default().with_rows(|rows| {
            rows.appearance = appearance;
        });
        let mut props = PropList::default();
        props.set(PropId::Type, PropValue::Str("number".into()));
        let out = super::props_of(&NodeFacts {
            id: 1,
            node_type: NodeType::TextInput,
            style: &style,
            props: &props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        });
        (
            out.contains_key("data-native"),
            out.contains_key("data-exact-textfield"),
        )
    };
    use exact_kernel::Appearance::{Auto, None, Textfield};
    assert_eq!(marks(Auto), (true, false));
    assert_eq!(marks(Textfield), (true, true));
    assert_eq!(marks(None), (false, false));
    assert!(include_str!("../index.html")
        .contains("input[data-exact-textfield]::-webkit-inner-spin-button"));
}

/// Every case of link_cases.tsv, which links.js reads too: the two write one
/// `target` and `rel` for the same authored props.
#[test]
fn a_link_writes_the_shared_cases() {
    let field = |f: &str| match f {
        "-" => None,
        "\"\"" => Some(String::new()),
        f => Some(f.to_owned()),
    };
    let mut wrong = Vec::new();
    for line in include_str!("link_cases.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let style = StyleProps::default();
        let mut props = PropList::new();
        props.set(PropId::Href, PropValue::Str(f[0].into()));
        if let Some(t) = field(f[1]) {
            props.set(PropId::Target, PropValue::Str(t.into()));
        }
        if let Some(r) = field(f[2]) {
            props.set(PropId::Rel, PropValue::Str(r.into()));
        }
        if let Some(role) = f.get(5) {
            props.set(PropId::AccessibilityRole, PropValue::Str((*role).into()));
        }
        let out = super::props_of(&NodeFacts {
            id: 1,
            node_type: NodeType::Pressable,
            style: &style,
            props: &props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        });
        let wrote = (out.get("target").cloned(), out.get("rel").cloned());
        if wrote != (field(f[3]), field(f[4])) {
            wrong.push(format!("{line}: wrote {wrote:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A link to an absolute URL opens outside the app, as natively, unless
/// its `target` is authored; a path stays (chat F11, hn-reader F3).
#[test]
fn a_link_out_of_the_app_opens_a_new_browsing_context() {
    let link_rel = |href: &str, target: Option<&str>, rel: Option<&str>| {
        let style = StyleProps::default();
        let mut props = PropList::new();
        props.set(PropId::Href, PropValue::Str(href.into()));
        if let Some(t) = target {
            props.set(PropId::Target, PropValue::Str(t.into()));
        }
        if let Some(r) = rel {
            props.set(PropId::Rel, PropValue::Str(r.into()));
        }
        let out = super::props_of(&NodeFacts {
            id: 1,
            node_type: NodeType::Pressable,
            style: &style,
            props: &props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        });
        let get = |k: &str| out.get(k).cloned();
        (get("target"), get("rel"))
    };
    let link = |href: &str, target: Option<&str>| link_rel(href, target, None);
    let out = (Some("_blank".into()), Some("external noopener".into()));
    assert_eq!(link("https://example.com/a", None), out);
    assert_eq!(link("//example.com/a", None), out);
    assert_eq!(link("/c/42", None), (None, None));
    assert_eq!(
        link("https://example.com/", Some("_self")),
        (Some("_self".into()), None)
    );
    let blank = (Some("_blank".into()), Some("noopener".into()));
    assert_eq!(link("/c/42", Some("_blank")), blank);
    // An authored `rel` keeps its tokens; the ones a new context needs join
    // it once, whatever their case (LLP 1141.002 D1).
    let kept = |rel: &str| (Some("_blank".into()), Some(rel.into()));
    assert_eq!(
        link_rel("https://example.com/", None, Some("noreferrer")),
        kept("noreferrer external noopener")
    );
    assert_eq!(
        link_rel("/c/42", Some("_blank"), Some("NoOpener help")),
        kept("NoOpener help")
    );
    assert_eq!(link_rel("/c/42", None, Some("help")).1, Some("help".into()));
    // A window's name is no new browsing context; HTML's keywords match in any case.
    assert_eq!(
        link("/compose", Some("compose")),
        (Some("compose".into()), None)
    );
    assert_eq!(
        link("/c/42", Some("_BLANK")),
        (Some("_BLANK".into()), Some("noopener".into()))
    );
}

/// @ref LLP 1075.003 §3.3 — every `data-` name this host writes on an
/// HTML element for a prop of its own is a word Contract refuses, so an
/// app's `data-*` never lands on one.
#[test]
fn every_data_name_the_host_writes_is_a_reserved_word() {
    let kinds = [
        NodeType::View,
        NodeType::Text,
        NodeType::Pressable,
        NodeType::TextInput,
        NodeType::Image,
        NodeType::NativeView,
        NodeType::ScrollView,
        NodeType::List,
        NodeType::Video,
        NodeType::WebView,
        NodeType::Canvas,
        NodeType::Svg,
        NodeType::Control,
    ];
    let mut unreserved = std::collections::BTreeSet::new();
    for prop in PropId::ALL {
        if prop == PropId::Dataset || svg_only(prop) {
            continue;
        }
        let value = match prop.kind() {
            PropKind::Str => PropValue::Str("x".into()),
            PropKind::Bool => PropValue::Bool(true),
            PropKind::Int => PropValue::Int(1),
            PropKind::Float => PropValue::Float(1.0),
        };
        for kind in kinds {
            for name in written(kind, prop, value.clone()).keys() {
                if let Some(word) = name.strip_prefix("data-") {
                    if !contract_lower::dataset::reserved(word) {
                        unreserved.insert(format!("`{name}` (from {})", prop.name()));
                    }
                }
            }
        }
    }
    let time = written_props(
        NodeType::View,
        &[
            (PropId::SemanticTag, PropValue::Str("time".into())),
            (PropId::Text, PropValue::Str("now".into())),
        ],
    );
    assert!(time.contains_key("data-time-shown"));
    for name in time.keys() {
        if let Some(word) = name.strip_prefix("data-") {
            if !contract_lower::dataset::reserved(word) {
                unreserved.insert(format!("`{name}` (from a formatted time)"));
            }
        }
    }
    assert!(
        unreserved.is_empty(),
        "not reserved in contract/lower/src/dataset.rs: {unreserved:?}"
    );
}

#[test]
fn menu_hints_write_no_dom_attributes() {
    for (kind, prop, value) in [
        (NodeType::Pressable, PropId::MenuPlacement, "help"),
        (NodeType::View, PropId::MenuRemove, "close-all"),
        (NodeType::View, PropId::MenuKeys, "close-window=none"),
    ] {
        let out = written(kind, prop, PropValue::Str(value.into()));
        assert!(out.get("data-menuplacement").is_none());
        assert!(out.get("data-menuremove").is_none());
    }
}

/// LLP 1045.000 D2: a Markdown node's faces go to the page with each
/// face's paint as the CSS a pill takes, and one that is none empty.
#[test]
fn a_faces_paint_is_written_as_css() {
    let faces = r##"[{"source":"@a","label":"","icon":"","title":"","color":"light-dark(#d52c36ff, #ff6762ff)","backgroundColor":"no colour"}]"##;
    let out = written(
        NodeType::TextInput,
        PropId::AtomFaces,
        PropValue::Str(faces.into()),
    );
    let written: serde_json::Value =
        serde_json::from_str(out.get("data-atom-faces").unwrap()).unwrap();
    assert_eq!(written[0]["color"], "light-dark(#d52c36ff, #ff6762ff)");
    assert_eq!(written[0]["backgroundColor"], "");
}

#[test]
fn a_dataset_is_one_attribute_per_word() {
    crate::link::link(crate::Linked {
        dataset: Some(crate::document::dataset),
        ..crate::link::linked()
    });
    let out = written(
        NodeType::View,
        PropId::Dataset,
        PropValue::Str(
            r#"{"large-title":"Inbox","datatransferurl":"https://:443/","datatransfer-label":"Card","trailing":"compose"}"#
                .into(),
        ),
    );
    assert_eq!(
        out.get("data-large-title").map(String::as_str),
        Some("Inbox")
    );
    assert_eq!(
        out.get("data-trailing").map(String::as_str),
        Some("compose")
    );
    assert!(out.get("data-dataset").is_none());
    // A drag's carrier is the host's, from the admitted prop, even where a baked plan gives the app the word
    assert!(out.get("data-datatransferurl").is_none());
    assert_eq!(
        out.get("data-datatransfer-label").map(String::as_str),
        Some("Card")
    );
    assert_eq!(
        crate::document::dataset(r#"{"a":"q\"\\\t\u0001","b":""}"#),
        vec![
            ("a".into(), "q\"\\\t\u{1}".into()),
            ("b".into(), String::new())
        ]
    );
}

#[test]
fn svg_geometry_attributes_preserve_css_lengths() {
    use exact_kernel::{StyleId, StyleValue};
    let props = PropList::new();
    for (length, expected) in [
        ("0", "0"),
        ("12px", "12"),
        ("25%", "25%"),
        ("2em", "2em"),
        ("0.5rem", "0.5rem"),
        ("50vh", "50vh"),
        ("10vw", "10vw"),
        ("5vmin", "5vmin"),
        ("8vmax", "8vmax"),
    ] {
        let mut style = StyleProps::default();
        style
            .set_dynamic(StyleId::Height, &StyleValue::Text(length.into()))
            .unwrap();
        let facts = NodeFacts {
            id: 1,
            node_type: NodeType::SvgViewport,
            style: &style,
            props: &props,
            is_root: false,
            inline_run: false,
            symbol_color: false,
            has_looks: false,
        };
        let mut out = super::SortedMap::new();
        super::svg_props_of(&|_, _| None, &facts, &mut out, Some(facts.id));
        assert_eq!(
            out.get("height").map(String::as_str),
            Some(expected),
            "{length}"
        );
    }
}

#[test]
fn complex_svg_geometry_attributes_take_the_initial_value() {
    use exact_kernel::{StyleId, StyleValue};
    exact_kernel::link_segments();
    for (kind, row, name) in [
        (NodeType::SvgViewport, StyleId::Height, "height"),
        (NodeType::SvgRadialGradient, StyleId::Cx, "cx"),
    ] {
        for length in [
            "calc(10vh + 10%)",
            "min(10vw, 50%)",
            "max(5px, 10vw)",
            "clamp(1px, 10vw, 100px)",
            "10svh",
            "10lvw",
            "10dvh",
            "env(viewport-segment-height 1 0)",
            "env(viewport-segment-height 1 0, 25%)",
            "ENV(viewport-segment-height 1 0, 25%)",
            "env(safe-area-inset-top)",
            "calc(env(viewport-segment-height 1 0) + 10%)",
            "min(env(viewport-segment-height 1 0), 50%)",
            "max(5px, env(viewport-segment-height 1 0))",
            "clamp(1px, env(viewport-segment-height 1 0), 100px)",
        ] {
            let mut style = StyleProps::default();
            style
                .set_dynamic(row, &StyleValue::Text(length.into()))
                .unwrap();
            let props = PropList::new();
            let facts = NodeFacts {
                id: 1,
                node_type: kind,
                style: &style,
                props: &props,
                is_root: false,
                inline_run: false,
                symbol_color: false,
                has_looks: false,
            };
            let mut out = super::SortedMap::new();
            super::svg_props_of(&|_, _| None, &facts, &mut out, Some(facts.id));
            assert!(out.get(name).is_none(), "{kind:?}: {length}");
        }
    }
}

/// A browser has no layout regions (LLP 1123 D10): each is written as the
/// safe area it resolves to on every host that reports none, its offset
/// and any calculation around it kept.
#[test]
fn a_layout_region_is_the_browsers_safe_area() {
    use exact_kernel::{StyleId, StyleValue};
    for (text, css) in [
        (
            "env(-exact-layout-margins-inset-left)",
            "padding-left:env(safe-area-inset-left)",
        ),
        (
            "env(-exact-readable-content-corners-inset-right)",
            "padding-left:env(safe-area-inset-right)",
        ),
        (
            "calc(env(-exact-safe-area-corners-inset-top) + 4px)",
            "padding-left:calc(env(safe-area-inset-top) + 4px)",
        ),
        (
            "max(16px, env(-exact-layout-margins-corners-inset-bottom))",
            "padding-left:max(16px, env(safe-area-inset-bottom))",
        ),
        (
            "max(16px, env(-exact-readable-content-inset-left, 8px))",
            "padding-left:max(16px, env(safe-area-inset-left, 8px))",
        ),
    ] {
        let mut style = StyleProps::default();
        style
            .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text(text.into()))
            .unwrap();
        let (out, _) = crate::css::css_text(&style, &[]);
        assert!(out.contains(css), "{text}: {out}");
        assert!(
            !out.contains("-exact-"),
            "no name a browser does not know: {out}"
        );
    }
}

/// A node's custom properties (LLP 1123 D5) are the browser's own: each
/// declaration's length, and a length reads one through `var()`, which the
/// browser substitutes.
#[test]
fn custom_properties_reach_the_browser_as_declarations() {
    use exact_kernel::{StyleId, StyleValue};
    let mut style = StyleProps::default();
    let declared = "--gap: 8px; --pad: calc(var(--gap) * 2)";
    style
        .set_dynamic(
            StyleId::SafeAreaProperties,
            &StyleValue::Text(declared.into()),
        )
        .unwrap();
    style
        .set_dynamic(
            StyleId::PaddingLeft,
            &StyleValue::Text("var(--pad, 4px)".into()),
        )
        .unwrap();
    // A fallback stands alone where the row's value does, so a sum keeps its `calc()`
    style
        .set_dynamic(
            StyleId::MarginTop,
            &StyleValue::Text("var(--missing, calc(10% + 2px))".into()),
        )
        .unwrap();
    let (out, _) = crate::css::css_text(&style, &[]);
    assert!(
        out.contains("--gap:8px;--pad:calc(2 * var(--gap));"),
        "{out}"
    );
    assert!(out.contains("padding-left:var(--pad, 4px)"), "{out}");
    // As host/web/tests/local-insets.test.mjs has the browser read it
    assert!(
        out.contains("margin-top:var(--missing, calc(10% + 2px))"),
        "{out}"
    );
}

/// An owner's inset (LLP 1123 D9, D17) reaches the browser as the custom
/// property it reads, alone or in a calculation.
#[test]
fn a_local_inset_is_the_browsers_custom_property() {
    use exact_kernel::{StyleId, StyleValue};
    for (text, css) in [
        (
            "var(--exact-safe-area-inset-top)",
            "padding-left:var(--exact-safe-area-inset-top)",
        ),
        (
            "max(16px, var(--exact-safe-area-inset-bottom))",
            "padding-left:max(16px, var(--exact-safe-area-inset-bottom))",
        ),
        (
            "calc(env(-exact-layout-margins-inset-left) + var(--exact-safe-area-inset-left))",
            "padding-left:calc(env(safe-area-inset-left) + var(--exact-safe-area-inset-left))",
        ),
    ] {
        let mut style = StyleProps::default();
        style
            .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text(text.into()))
            .unwrap();
        let (out, _) = crate::css::css_text(&style, &[]);
        assert!(out.contains(css), "{text}: {out}");
    }
    // An author's own value is the custom property on the element, which
    // its subtree inherits (D17); main's opt-out of a route clearance the web
    // never makes writes nothing and is no row skipped, and D4's ignore, which
    // the browser has no counterpart for, writes nothing and is skipped.
    let mut style = StyleProps::default();
    let own = StyleValue::Text("calc(var(--exact-safe-area-inset-top) + 8px)".into());
    style.set_dynamic(StyleId::LocalInsetBottom, &own).unwrap();
    let off = StyleValue::Text("top bottom".into());
    style.set_dynamic(StyleId::SafeArea, &off).unwrap();
    let ignore = StyleValue::Text("container top".into());
    style.set_dynamic(StyleId::SafeAreaIgnore, &ignore).unwrap();
    let align = StyleValue::Text("bottom".into());
    style
        .set_dynamic(StyleId::SafeAreaIgnoreAlign, &align)
        .unwrap();
    // Nor does a reservation (D11)
    let reserved = [
        StyleId::AdditionalSafeAreaTop,
        StyleId::AdditionalSafeAreaRight,
        StyleId::AdditionalSafeAreaBottom,
        StyleId::AdditionalSafeAreaLeft,
        StyleId::SafeAreaPaddingTop,
        StyleId::SafeAreaPaddingRight,
        StyleId::SafeAreaPaddingBottom,
        StyleId::SafeAreaPaddingLeft,
    ];
    for row in reserved {
        style.set_dynamic(row, &StyleValue::Number(20.0)).unwrap();
    }
    // Nor do reach, extension and a scroller's insets and edge effects (D13, D14)
    let scroll_lengths = [
        StyleId::ScrollContentInsetTop,
        StyleId::ScrollContentInsetRight,
        StyleId::ScrollContentInsetBottom,
        StyleId::ScrollContentInsetLeft,
        StyleId::ScrollVerticalIndicatorInsetsTop,
        StyleId::ScrollVerticalIndicatorInsetsRight,
        StyleId::ScrollVerticalIndicatorInsetsBottom,
        StyleId::ScrollVerticalIndicatorInsetsLeft,
        StyleId::ScrollHorizontalIndicatorInsetsTop,
        StyleId::ScrollHorizontalIndicatorInsetsRight,
        StyleId::ScrollHorizontalIndicatorInsetsBottom,
        StyleId::ScrollHorizontalIndicatorInsetsLeft,
        StyleId::SafeAreaExtendBoundsTop,
        StyleId::SafeAreaExtendBoundsRight,
        StyleId::SafeAreaExtendBoundsBottom,
        StyleId::SafeAreaExtendBoundsLeft,
    ];
    for row in scroll_lengths {
        style.set_dynamic(row, &StyleValue::Number(20.0)).unwrap();
    }
    let scroll_words = [
        (StyleId::SafeAreaReach, "edges"),
        (StyleId::SafeAreaReachEdges, "top"),
        (StyleId::SafeAreaExtend, "top"),
        (StyleId::ScrollInsetAdjustment, "never"),
        (StyleId::ScrollIndicatorAdjustment, "none"),
        (StyleId::SafeAreaTrack, "observed-max"),
        (StyleId::SafeAreaAspectFit, "16 / 9"),
        (StyleId::ScrollEdgeEffectSoft, "top"),
        (StyleId::ScrollEdgeEffectHard, "bottom"),
        (StyleId::ScrollEdgeEffectHidden, "left"),
    ];
    for (row, words) in scroll_words {
        style
            .set_dynamic(row, &StyleValue::Text(words.into()))
            .unwrap();
    }
    let (out, skipped) = crate::css::css_text(&style, &[]);
    let own = "--exact-safe-area-inset-bottom:calc(8px + var(--exact-safe-area-inset-top));";
    assert_eq!(out, own);
    let browserless = [StyleId::SafeAreaIgnore, StyleId::SafeAreaIgnoreAlign]
        .into_iter()
        .chain(reserved)
        .chain(scroll_lengths)
        .chain(scroll_words.map(|(row, _)| row));
    let mut expected: Vec<_> = browserless.collect();
    let mut rows: Vec<_> = skipped.iter().map(|s| s.row).collect();
    expected.sort_by_key(|row| *row as u16);
    rows.sort_by_key(|row| *row as u16);
    assert_eq!(rows, expected);
    assert!(skipped
        .iter()
        .all(|s| s.reason == crate::css::NO_BROWSER_FORM));
    // A clear of the ignore, row 256, past a `u8` style id, writes nothing
    // too, nor does a reservation's
    let ignore = [StyleId::SafeAreaIgnore, StyleId::SafeAreaIgnoreAlign];
    let scroll = scroll_lengths
        .into_iter()
        .chain(scroll_words.map(|(row, _)| row));
    for row in ignore.into_iter().chain(reserved).chain(scroll) {
        style.mask.clear(row);
        style.written.set(row);
    }
    assert_eq!(crate::css::css_text(&style, &[]).0, own);
}

/// LLP 1116.018 D3: a live region's `aria-atomic` reaches the page.
#[test]
fn a_live_region_says_whether_it_is_announced_whole() {
    let style = StyleProps::default();
    let mut props = PropList::default();
    props.set(PropId::AccessibilityLive, PropValue::Str("polite".into()));
    props.set(PropId::AccessibilityAtomic, PropValue::Bool(true));
    let facts = NodeFacts {
        id: 1,
        node_type: NodeType::Text,
        style: &style,
        props: &props,
        is_root: false,
        inline_run: false,
        symbol_color: false,
        has_looks: false,
    };
    let out = super::props_of(&facts);
    assert_eq!(out.get("aria-live").map(String::as_str), Some("polite"));
    assert_eq!(out.get("aria-atomic").map(String::as_str), Some("true"));
}

/// @ref LLP 1020.002 D5 — every frame grants its guest fullscreen, sandboxed
/// or not; no other element is told.
#[test]
fn a_frame_grants_its_guest_fullscreen() {
    let sandboxed = written(
        NodeType::WebView,
        PropId::Sandbox,
        PropValue::Str("allow-scripts".into()),
    );
    assert_eq!(
        sandboxed.get("allow").map(String::as_str),
        Some("fullscreen *")
    );
    assert_eq!(
        written(NodeType::Video, PropId::Src, PropValue::Str("a.mp4".into())).get("allow"),
        None
    );
}

#[test]
fn an_active_descendant_is_written_as_the_aria_attribute() {
    for value in ["option-apple", ""] {
        let out = written(
            NodeType::TextInput,
            PropId::AccessibilityActiveDescendant,
            PropValue::Str(value.into()),
        );
        assert_eq!(
            out.get("aria-activedescendant").map(String::as_str),
            Some(value)
        );
    }
}

/// LLP 1047.003 D1: every attribute `props_of` writes by name (an `insert` or
/// `get_or_insert_with` of a literal, in element.rs and the symbol marks) is in
/// `attributes_by_data`, which the JS target's build counts where data sets a
/// node's props or styles; one missing there could lose its rules.
#[test]
fn every_attribute_props_of_derives_is_one_data_can_give() {
    let source = [
        include_str!("element.rs"),
        include_str!("element_symbol.rs"),
    ]
    .concat();
    let body = &source[source.find("pub fn props_of").unwrap()..];
    let listed: std::collections::BTreeSet<&str> = [
        NodeType::View,
        NodeType::Pressable,
        NodeType::Control,
        NodeType::TextInput,
        NodeType::Image,
    ]
    .into_iter()
    .flat_map(super::attributes_by_data)
    .collect();
    let mut missing = Vec::new();
    for call in ["insert(", "get_or_insert_with("] {
        for at in body.match_indices(call).map(|(at, _)| at + call.len()) {
            let rest = body[at..].trim_start();
            if let Some(name) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
                if name != "data-" && !listed.contains(name) {
                    missing.push(name.to_owned());
                }
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn decoding_prop_projects_valid_words_and_defaults_others_to_async() {
    for (input, expected) in [
        ("sync", "sync"),
        ("auto", "auto"),
        ("async", "async"),
        ("bogus", "async"),
    ] {
        let out = written(
            NodeType::Image,
            PropId::Decoding,
            PropValue::Str(input.into()),
        );
        assert_eq!(out.get("decoding").map(String::as_str), Some(expected));
    }
}
