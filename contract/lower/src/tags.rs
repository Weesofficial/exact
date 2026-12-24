//! The tag and attribute table: Contract's view vocabulary onto the kernel's.
//!
//! @ref LLP 1004 D2 (kernel ordinals from `exact-kernel`, never redeclared)
//! @ref LLP 1115 §2 (names stay CSS: every row here is a
//! CSS property or an HTML attribute by its CSS/HTML name)
//! @ref LLP 1017 §8.1 (the literal CSS names, hyphens as grammar, no aliases;
//! `testId` and explicitly declared host-policy props aside)
//!
//! A tag names a kernel node type plus fixed rows (`column` is a `View` with
//! `flex-direction: column`); an attribute names one or more kernel style rows
//! or one prop, or is a handler. Anything not in the table is a rejection
//! with a stable id — there is no fallback attribute, and an old spelling
//! (`size`, `fontSize`, `radius`, `label`) is refused with the CSS name it
//! became.
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::BindingsRow;
/// What an attribute lowers to.
#[derive(Debug, Clone, PartialEq)]
pub enum AttrTarget {
    /// One or more style rows that all take the attribute's value.
    Styles(&'static [StyleId]),
    /// One prop.
    Prop(PropId),
    /// A boolean prop with the inverse of the authored value.
    InvertedBoolProp(PropId),
    /// A handler for the named event.
    Handler(&'static str),
    /// CSS `flex` shorthand — grow, shrink, and basis together.
    Flex,
    /// CSS border and text-decoration shorthands.
    Shorthand,
    /// A canvas's surface binding: `surface=name(args)` (LLP 1009 D3).
    Surface,
    /// `metadata=MediaMetadata(…)` on `audio` or `video`: four string props,
    /// one a field (LLP 1098 D1).
    MediaMetadata,
    /// A draggable link's public and local representations (LLP 1263.003 D1).
    DataTransfer,
}
/// A tag's node type, its fixed rows, and how positional arguments land.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// The kernel node type.
    pub node_type: NodeType,
    /// Rows every instance of this tag sets, as (style row, enum value name).
    pub fixed_styles: &'static [(StyleId, &'static str)],
    /// Props every instance sets, as (prop, text).
    pub fixed_props: &'static [(PropId, &'static str)],
    /// The prop the first positional argument fills, if any.
    pub positional: Option<PropId>,
}
#[rustfmt::skip] #[doc = "Look up a tag."] // Keep linked panic locations.
pub fn tag(name: &str) -> Option<Tag> {
    let fe = |fixed_props: &'static [(PropId, &'static str)]| Tag {
        node_type: NodeType::SvgFe,
        fixed_styles: &[],
        fixed_props,
        positional: None,
    };
    let view = |fixed_styles: &'static [(StyleId, &'static str)],
                fixed_props: &'static [(PropId, &'static str)]| Tag {
        node_type: NodeType::View,
        fixed_styles,
        fixed_props,
        positional: None,
    };
    Some(match name {
        "view" | "box" => view(&[], &[]),
        // @ref LLP 1210.000 D1/D2/D4.1/D5.1 — host-contained FirstParty (`X3RS`) and
        // Sandboxed (`X3WD`) reactive-document slots clip overflowing children.
        "remote-surface" => view(
            &[
                (StyleId::OverflowX, "hidden"),
                (StyleId::OverflowY, "hidden"),
            ],
            &[(PropId::SemanticTag, "remote-surface")],
        ),
        "widget-surface" => view(
            &[
                (StyleId::OverflowX, "hidden"),
                (StyleId::OverflowY, "hidden"),
            ],
            &[(PropId::SemanticTag, "widget-surface")],
        ),
        "column" => view(
            &[
                (StyleId::Display, "flex"),
                (StyleId::FlexDirection, "column"),
            ],
            &[],
        ),
        "row" => view(
            &[(StyleId::Display, "flex"), (StyleId::FlexDirection, "row")],
            &[],
        ),
        "dialog" => view(
            &[(StyleId::PositionType, "absolute")],
            &[(PropId::SemanticTag, "dialog")],
        ),
        // @ref LLP 1021 D1 — HTML's separator, one hairline (LLP 1115.000
        // D10.3); void.
        "hr" => view(crate::menus::HR, &[(PropId::SemanticTag, "hr")]),
        "main" => view(&[], &[(PropId::SemanticTag, "main")]),
        "header" => view(&[], &[(PropId::SemanticTag, "header")]),
        "nav" => view(&[], &[(PropId::SemanticTag, "nav")]),
        "section" => view(&[], &[(PropId::SemanticTag, "section")]),
        "footer" => view(&[], &[(PropId::SemanticTag, "footer")]),
        "article" => view(&[], &[(PropId::SemanticTag, "article")]),
        "aside" => view(&[], &[(PropId::SemanticTag, "aside")]),
        "list" => Tag {
            node_type: NodeType::List,
            fixed_styles: &[],
            fixed_props: &[(PropId::AccessibilityRole, "list")],
            positional: None,
        },
        "scroll" => Tag {
            node_type: NodeType::ScrollView,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        "time" => Tag {
            node_type: NodeType::Text,
            fixed_styles: &[],
            fixed_props: &[(PropId::SemanticTag, "time")],
            positional: None,
        },
        "text" | "p" => Tag {
            node_type: NodeType::Text,
            fixed_styles: &[],
            fixed_props: if name == "p" { &[(PropId::AccessibilityRole, "paragraph")] } else { &[] },
            positional: Some(PropId::Text),
        },
        "strong" => Tag {
            node_type: NodeType::Text,
            fixed_styles: &[(StyleId::FontWeight, "700")],
            fixed_props: &[(PropId::SemanticTag, "strong")],
            positional: Some(PropId::Text),
        },
        "em" => Tag {
            node_type: NodeType::Text,
            fixed_styles: &[(StyleId::FontStyle, "italic")],
            fixed_props: &[(PropId::SemanticTag, "em")],
            positional: Some(PropId::Text),
        },
        "blockquote" => view(&[], &[(PropId::AccessibilityRole, "blockquote")]),
        "ul" => view(&[], &[(PropId::SemanticTag, "ul"), (PropId::AccessibilityRole, "list")]),
        "ol" => view(&[], &[(PropId::SemanticTag, "ol"), (PropId::AccessibilityRole, "list")]),
        "li" => view(&[], &[(PropId::SemanticTag, "li"), (PropId::AccessibilityRole, "listitem")]),
        // Chrome's `<button>`: a block whose content the kernel centres as HTML's anonymous
        // button box does, with the UA sheet's `text-align: center`. An authored `display`
        // makes it a flex or grid container, as in Chrome. @ref LLP 1104 D1, D2 — lowering
        // chooses native or bare from the author's rows and face; the tag has no fixed
        // appearance.
        "button" => Tag {
            node_type: NodeType::Pressable,
            fixed_styles: &[(StyleId::TextAlign, "center")],
            fixed_props: &[(PropId::AccessibilityRole, "button")],
            positional: None,
        },
        "link" => Tag {
            node_type: NodeType::Pressable,
            fixed_styles: &[],
            fixed_props: &[(PropId::AccessibilityRole, "link")],
            positional: None,
        },
        "textarea" => Tag {
            node_type: NodeType::TextInput,
            fixed_styles: &[
                (StyleId::WhiteSpace, "pre-wrap"),
                (StyleId::OverflowWrap, "break-word"),
            ],
            fixed_props: &[(PropId::SemanticTag, "textarea")],
            positional: None,
        },
        "input" => Tag {
            node_type: NodeType::TextInput,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // A bare <canvas> is 300×150 on the web: its natural size, which the
        // kernel gives it (a replaced element, not authored rows).
        "canvas" => Tag {
            node_type: NodeType::Canvas,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1020 D1 — a bare <iframe> is a 300×150 replaced element:
        // the default object size, which the kernel gives it.
        "iframe" => Tag {
            node_type: NodeType::WebView,
            fixed_styles: &[],
            fixed_props: &[],
            positional: Some(PropId::Src),
        },
        "video" => Tag {
            node_type: NodeType::Video,
            fixed_styles: &[(StyleId::ObjectFit, "contain")],
            fixed_props: &[],
            positional: Some(PropId::Src),
        },
        "audio" => crate::media::AUDIO,
        "image" => Tag {
            node_type: NodeType::Image,
            fixed_styles: &[],
            fixed_props: &[],
            positional: Some(PropId::ImageSource),
        },
        // @ref LLP 1055 D1/D3 — inline SVG: a 300×150 replaced box that
        // clips, as the UA's `svg:not(:root) { overflow: hidden }` does.
        "svg" => Tag {
            node_type: NodeType::Svg,
            fixed_styles: &[
                (StyleId::OverflowX, "hidden"),
                (StyleId::OverflowY, "hidden"),
            ],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1055.000 D7/D8 — definitions and references; a `symbol`
        // clips, as the UA's `symbol { overflow: hidden }` does.
        "symbol" => Tag {
            node_type: NodeType::SvgSymbol,
            fixed_styles: &[
                (StyleId::OverflowX, "hidden"),
                (StyleId::OverflowY, "hidden"),
            ],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1055.000 D9 — a marker clips to its viewport, as the UA's
        // `marker { overflow: hidden }` does.
        "marker" => Tag {
            node_type: NodeType::SvgMarker,
            fixed_styles: &[
                (StyleId::OverflowX, "hidden"),
                (StyleId::OverflowY, "hidden"),
            ],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1055.000 D7/D10 — a mask and a pattern render only where
        // they are referenced; a pattern's tile clips its content, which the hosts do (no row says so).
        "mask" => Tag {
            node_type: NodeType::SvgMask,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        "pattern" => Tag {
            node_type: NodeType::SvgPattern,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1055.000 D13, §8 — HTML inside an `svg`: its children are boxes.
        // The web draws it; native hosts refuse it by name at run time (one plan serves every
        // host).
        "foreignObject" => Tag {
            node_type: NodeType::SvgForeignObject,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1055.000 D14 — a filter and its primitives; a primitive's
        // tag is its `fe` prop.
        "filter" => Tag {
            node_type: NodeType::SvgFilter,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        "feBlend" => fe(&[(PropId::Fe, "feBlend")]),
        "feColorMatrix" => fe(&[(PropId::Fe, "feColorMatrix")]),
        "feComponentTransfer" => fe(&[(PropId::Fe, "feComponentTransfer")]),
        "feComposite" => fe(&[(PropId::Fe, "feComposite")]),
        "feConvolveMatrix" => fe(&[(PropId::Fe, "feConvolveMatrix")]),
        "feDiffuseLighting" => fe(&[(PropId::Fe, "feDiffuseLighting")]),
        "feDisplacementMap" => fe(&[(PropId::Fe, "feDisplacementMap")]),
        "feDropShadow" => fe(&[(PropId::Fe, "feDropShadow")]),
        "feFlood" => fe(&[(PropId::Fe, "feFlood")]),
        "feFuncR" => fe(&[(PropId::Fe, "feFuncR")]),
        "feFuncG" => fe(&[(PropId::Fe, "feFuncG")]),
        "feFuncB" => fe(&[(PropId::Fe, "feFuncB")]),
        "feFuncA" => fe(&[(PropId::Fe, "feFuncA")]),
        "feGaussianBlur" => fe(&[(PropId::Fe, "feGaussianBlur")]),
        "feMerge" => fe(&[(PropId::Fe, "feMerge")]),
        "feMergeNode" => fe(&[(PropId::Fe, "feMergeNode")]),
        "feMorphology" => fe(&[(PropId::Fe, "feMorphology")]),
        "feOffset" => fe(&[(PropId::Fe, "feOffset")]),
        "feSpecularLighting" => fe(&[(PropId::Fe, "feSpecularLighting")]),
        "feTile" => fe(&[(PropId::Fe, "feTile")]),
        "feTurbulence" => fe(&[(PropId::Fe, "feTurbulence")]),
        "feDistantLight" => fe(&[(PropId::Fe, "feDistantLight")]),
        "fePointLight" => fe(&[(PropId::Fe, "fePointLight")]),
        "feSpotLight" => fe(&[(PropId::Fe, "feSpotLight")]),
        // @ref LLP 1055.000 D11 — a run of SVG text, its string positional.
        "tspan" => Tag {
            node_type: NodeType::SvgTSpan,
            fixed_styles: &[],
            fixed_props: &[],
            positional: Some(PropId::Text),
        },
        "defs" | "linearGradient" | "radialGradient" | "stop" | "use" | "clipPath" => Tag {
            node_type: match name {
                "defs" => NodeType::SvgDefs,
                "clipPath" => NodeType::SvgClipPath,
                "linearGradient" => NodeType::SvgLinearGradient,
                "radialGradient" => NodeType::SvgRadialGradient,
                "stop" => NodeType::SvgStop,
                _ => NodeType::SvgUse,
            },
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        "g" | "path" | "polyline" | "polygon" | "circle" | "ellipse" | "line" | "rect" => Tag {
            node_type: match name {
                "g" => NodeType::SvgGroup,
                "path" => NodeType::SvgPath,
                "polyline" => NodeType::SvgPolyline,
                "polygon" => NodeType::SvgPolygon,
                "circle" => NodeType::SvgCircle,
                "ellipse" => NodeType::SvgEllipse,
                "line" => NodeType::SvgLine,
                _ => NodeType::SvgRect,
            },
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1069.001 D1, D2 — HTML's `select`: the platform's pop-up
        // control, its options its children. ARIA's role for a one-line
        // select is `combobox`. @ref LLP 1115.000 D10.4 — no wider than what
        // holds it: the web sizes a select to its longest option, which can
        // outgrow a phone, where a pop-up button never runs past its
        // container. Implied, so an authored `max-width` replaces it.
        "select" => Tag {
            node_type: NodeType::Control,
            fixed_styles: crate::controls::CONTAINED,
            fixed_props: &[
                (PropId::Type, "select"),
                (PropId::AccessibilityRole, "combobox"),
            ],
            positional: None,
        },
        // @ref LLP 1069.001 — HTML's `progress` with no
        // `value`, indeterminate: the platform's activity indicator, a
        // measured leaf (20 × 20 until sized); the lowering adds `aria-busy`.
        // @ref LLP 1116 D8 — with a `value` (and `max`, strings as a
        // range's), the determinate bar, sized by HTML's UA sheet. ARIA's
        // role is `progressbar` either way.
        "progress" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[
                (PropId::Type, "progress"),
                (PropId::AccessibilityRole, "progressbar"),
            ],
            positional: None,
        },
        // An option is a paragraph a closed select never lays out: HTML's
        // `option` shows only in the menu the host builds from it.
        "option" => Tag {
            node_type: NodeType::Text,
            fixed_styles: &[(StyleId::Display, "none")],
            fixed_props: &[(PropId::SemanticTag, "option")],
            positional: Some(PropId::Text),
        },
        // @ref LLP 1048.003 D1 — the document's metadata: no space, no children.
        "head" => Tag {
            node_type: NodeType::Head,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // @ref LLP 1153 D7 — HTML's table and description list (`tables.rs`).
        "table" | "caption" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td" | "dl" | "dt"
        | "dd" => crate::tables::tag(name),
        _ => return None,
    })
}
pub(crate) fn paragraph(tag: &str) -> bool {
    matches!(tag, "text" | "p")
}
/// Whether an attribute sets style rows.
pub fn style(name: &str) -> bool {
    // A state part's row (`:disabled opacity`, LLP 1121 D8) is the row it is.
    let name = contract_syntax::state::state_of(name).map_or(name, |(_, row)| row);
    matches!(
        attr(name),
        Some(AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand)
    )
}
mod valued;
pub(crate) use valued::requires_authored_value;
pub use valued::{attr_valued, prop_ty, rows, PropTy};

/// Look up an attribute.
pub fn attr(name: &str) -> Option<AttrTarget> {
    use AttrTarget::{DataTransfer, Handler, InvertedBoolProp, MediaMetadata, Prop, Surface};
    use PropId::*;
    let hint = crate::images::hint;
    #[cfg(test)]
    let hint = crate::images::tests::lookup(crate::images::tests::Caller::Attr, hint);
    if let Some(prop) = hint(name).or_else(|| valued::insets(name)) {
        return Some(Prop(prop));
    }
    if let Some(("active", row)) = contract_syntax::state::state_of(name) {
        return crate::states::active_target(row);
    }
    if let Some(target) = crate::style_names::lookup(name) {
        return Some(target);
    }
    Some(match name {
        "-exact-lift-shape" => Prop(LiftInset),
        "-exact-lift-background" => Prop(LiftBackground),
        "-exact-safe-area-extend" => Prop(SafeAreaExtend),
        "datetime" => Prop(Datetime),
        "format" => Prop(TimeFormat),
        "start" => Prop(Start),
        "end" => Prop(End),
        // handlers (the web's events, LLP 1005 §3)
        "loadedmetadata" => Handler("loadedmetadata"),
        "durationchange" => Handler("durationchange"),
        "timeupdate" => Handler("timeupdate"),
        "play" => Handler("play"),
        "playing" => Handler("playing"),
        "pause" => Handler("pause"),
        "ended" => Handler("ended"),
        "waiting" => Handler("waiting"),
        "seeking" => Handler("seeking"),
        "seeked" => Handler("seeked"),
        "ratechange" => Handler("ratechange"),
        "volumechange" => Handler("volumechange"),
        "error" => Handler("error"),
        "fullscreenchange" => Handler("fullscreenchange"),
        // An `image` floated or stopped floating in picture in picture
        // (`requestPictureInPicture`, LLP 1042 §9).
        "enterpictureinpicture" => Handler("enterpictureinpicture"),
        "leavepictureinpicture" => Handler("leavepictureinpicture"),
        // The request failed: HTML's rejected promise, as an event with its reason.
        "pictureinpictureerror" => Handler("pictureinpictureerror"),
        "canplay" => Handler("canplay"),
        // @ref LLP 1098 D1, D2 — the media session: `metadata=` claims it,
        // the six actions by `setActionHandler`'s names, and the seconds a
        // seek moves when the platform gives none.
        "metadata" => MediaMetadata,
        "dataTransfer" => DataTransfer,
        "decorations" => Prop(Decorations),
        // LLP 1045.000 D3: a Markdown node's atom kinds and faces (the
        // lowerer's `bind_atoms` and `bind_atom_faces` read them first).
        "atoms" => Prop(Atoms),
        "atomFaces" => Prop(AtomFaces),
        // LLP 1045 D11: a Markdown editor's base direction per line.
        "paragraphDirs" => Prop(ParagraphDirs),
        "alertPart" => Prop(AlertPart),
        "defaultSurface" => Prop(DefaultSurface),
        "seekbackward" => Handler("seekbackward"),
        "seekforward" => Handler("seekforward"),
        "seekto" => Handler("seekto"),
        "previoustrack" => Handler("previoustrack"),
        "nexttrack" => Handler("nexttrack"),
        "stop" => Handler("stop"),
        "seekbackwardOffset" => Prop(SeekbackwardOffset),
        "seekforwardOffset" => Prop(SeekforwardOffset),
        "press" => Handler("press"),
        // @ref LLP 1069.001 D4 — HTML's two: `input` as the value moves (a
        // text field's every keystroke), `change` when it is committed.
        "change" => Handler("change"),
        "input" => Handler("input"),
        "checked" => Prop(Checked),
        // HTML's radio button group.
        "name" => Prop(Name),
        // @ref LLP 1069.002 D1, D2 — a file input's types and count, and
        // HTML's `cancel` when its picker is dismissed.
        "accept" => Prop(Accept),
        "multiple" => Prop(Multiple),
        // @ref LLP 1069.001 D1 — a range's and a date's bounds, HTML's.
        "min" => Prop(Min),
        "max" => Prop(Max),
        "step" => Prop(Step),
        "rows" => Prop(Rows),
        "maxlength" => Prop(Maxlength),
        "cancel" => Handler("cancel"),
        "close" => Handler("close"),
        "toggle" => Handler("toggle"),
        "select" => Handler("select"),
        "hover" => Handler("hover"),
        "focus" => Handler("focus"),
        "blur" => Handler("blur"),
        "focusin" => Handler("focusin"),
        "focusout" => Handler("focusout"),
        "keydown" => Handler("key"),
        "keycapture" => Handler("keycapture"),
        // DOM's `keyup`: a key's release, bubbling as `keydown` does.
        "keyup" => Handler("keyup"),
        "submit" => Handler("submit"),
        "load" => Handler("load"),
        "message" => Handler("message"),
        "contextmenu" => Handler("contextmenu"),
        "dblclick" => Handler("dblclick"),
        "pointerdown" => Handler("pointerdown"), // LLP 1005 §Events, DOM's own
        "pointerup" => Handler("pointerup"),
        "pointermove" => Handler("pointermove"), // LLP 1056 §3 stage 3
        "beforeunload" => Handler("beforeunload"),
        // @ref LLP 1125 D8 — Each mounted listener receives messages from its listed inputs.
        "midimessage" => Handler("midimessage"),
        "midiinputs" => Prop(MidiInputs),
        "dropAccept" => Prop(DropAccept),
        "dropReject" => Prop(DropReject),
        "wheel" => Handler("wheel"),
        "drop" => Handler("drop"),
        "dragenter" => Handler("dragenter"),
        "dragover" => Handler("dragover"),
        "dragleave" => Handler("dragleave"),
        "dragstart" => Handler("dragstart"),
        "dragend" => Handler("dragend"),
        // A press on an inline atom (LLP 1045.000 D7).
        "atompress" => Handler("atompress"),
        "copy" => Handler("copy"),
        "cut" => Handler("cut"),
        "paste" => Handler("paste"),
        "beforeinput" => Handler("beforeinput"),
        "compositionend" => Handler("compositionend"),
        "selectionchange" => Handler("selectionchange"),
        "reachstart" => Handler("reachstart"),
        "intersect" => Handler("intersect"),
        "intersect-margin" => Prop(IntersectMargin),
        "reachend" => Handler("reachend"),
        "swiperight" => Handler("swiperight"),
        "swipeleft" => Handler("swipeleft"),
        "refresh" => Handler("refresh"),
        "scroll" => Handler("scroll"),
        "scrollend" => Handler("scrollend"),
        "scrolldragstart" => Handler("scrolldragstart"),
        "scrolldragend" => Handler("scrolldragend"),
        "pan" => Handler("pan"),
        "pancancel" => Handler("pancancel"),
        "panrelease" => Handler("panrelease"),
        "navigate" => Handler("navigate"),
        // @ref LLP 1115.000 D5.5 — the history swipe the host tracks.
        "historyswipe" => Handler("historyswipe"),
        // @ref LLP 1020.002 D2 — an iframe's guest, by the Navigation API's
        // event names (an iframe's `navigate=` is its guest's too).
        "currententrychange" => Handler("currententrychange"),
        "navigatesuccess" => Handler("navigatesuccess"),
        "navigateerror" => Handler("navigateerror"),
        // @ref LLP 1020.002 D5 — a guest's window request and its downloads.
        "newwindow" => Handler("newwindow"),
        "download" => Handler("download"),
        // @ref LLP 1020.002 D7 — the answer to a frame's `captureScreenshot`.
        "capture" => Handler("capture"),
        // @ref LLP 1020.002 D9 — an agent-controlled frame's dialog.
        "userpromptopened" => Handler("userpromptopened"),
        "detentrelease" => Handler("detentrelease"),
        "longpress" => Handler("longpress"),
        "keyboardgeometrychange" => Handler("keyboardgeometrychange"),
        "heightrelease" => Handler("heightrelease"),
        "transformgeometry" => Handler("transformgeometry"),
        "transformrelease" => Handler("transformrelease"),
        "reorderdrop" => Handler("reorderdrop"),
        "reorderFor" => Prop(ReorderFor),
        "reorderGroup" => Prop(ReorderGroup),
        "transformDragFor" => Prop(TransformDragFor),
        "heightDragFor" => Prop(HeightDragFor),
        "surface" => Surface, // the canvas's surface (LLP 1009 D3)
        // props (HTML and ARIA attribute names; `testId` is Exact's)
        "poster" => Prop(Poster),
        "autoplay" => Prop(Autoplay),
        "controls" => Prop(Controls),
        "loop" => Prop(Loop),
        "muted" => Prop(Muted),
        "preload" => Prop(Preload),
        "playsinline" => Prop(Playsinline),
        "crossorigin" => Prop(Crossorigin),
        "controlslist" => Prop(Controlslist),
        "disablepictureinpicture" => Prop(Disablepictureinpicture),
        "disableremoteplayback" => Prop(Disableremoteplayback),
        "volume" => Prop(Volume),
        "playbackRate" => Prop(PlaybackRate),
        "currentTime" => Prop(CurrentTime),
        "paused" => Prop(Paused),
        "audiovisualBackgroundPlaybackPolicy" => Prop(AudiovisualBackgroundPlaybackPolicy),
        "playbackVisibilityThreshold" => Prop(PlaybackVisibilityThreshold),
        "preservesPitch" => Prop(PreservesPitch),
        "canStartPictureInPictureAutomaticallyFromInline" => {
            Prop(CanStartPictureInPictureAutomaticallyFromInline)
        }
        "exitsFullScreenWhenPlaybackEnds" => Prop(ExitsFullScreenWhenPlaybackEnds),
        "showsTimecodes" => Prop(ShowsTimecodes),
        "allowsVideoFrameAnalysis" => Prop(AllowsVideoFrameAnalysis),
        "requiresLinearPlayback" => Prop(RequiresLinearPlayback),
        "preferredPeakBitRate" => Prop(PreferredPeakBitRate),
        "preferredForwardBufferDuration" => Prop(PreferredForwardBufferDuration),
        "automaticallyWaitsToMinimizeStalling" => Prop(AutomaticallyWaitsToMinimizeStalling),
        "preventsDisplaySleepDuringVideoPlayback" => Prop(PreventsDisplaySleepDuringVideoPlayback),
        // `head`'s fields (LLP 1048.003 D1); they belong to `head` alone.
        "title" => Prop(HeadTitle),
        "description" => Prop(HeadDescription),
        "image" => Prop(HeadImage),
        "canonical" => Prop(HeadCanonical),
        "robots" => Prop(HeadRobots),
        "status" => Prop(HeadStatus),
        "edited" => Prop(HeadEdited),
        // `scroll document=(expr)`: the page's scroller when it holds (LLP 1048.003 D4); bare is `=true`.
        "document" => Prop(ScrollDocument),
        "virtualized" => Prop(Virtualized),
        "testId" => Prop(TestId),
        "navigationKey" => Prop(NavigationKey),
        "navigationBack" => Prop(NavigationBack),
        "navigationHistory" => Prop(NavigationHistory),
        "navigationPresentation" => Prop(NavigationPresentation),
        "navigationDetent" => Prop(NavigationDetent),
        "navigationInitialDetent" => Prop(NavigationInitialDetent),
        "navigationDetentRequest" => Prop(NavigationDetentRequest),
        "navigationSelectedDetent" => Prop(NavigationSelectedDetent),
        "navigationGrabber" => Prop(NavigationGrabber),
        // @ref LLP 1125 D11 — the Screen Wake Lock API's one type, on any element.
        "wakelock" => Prop(Wakelock),
        // @ref LLP 1133.029 D1 — the Screen Orientation API's lock types, on any element.
        "orientationlock" => Prop(Orientationlock),
        // @ref LLP 1115.000 D5.2 — a route's say over the platform's bar:
        // `none` for a full-bleed screen.
        "navigationBar" => Prop(NavigationBar),
        "navigationSource" => Prop(NavigationSource),
        "sharedElement" => Prop(SharedElement),
        // @ref LLP 1075.003 §3.5 — the route's content scroll view, by HTML id.
        "navigationScroll" => Prop(NavigationScroll),
        "searchResultsPlacement" => Prop(SearchResultsPlacement),
        // @ref LLP 1116.004 D1.2 — a wide window's split: "none", or the list column's width.
        "navigationSplit" => Prop(NavigationSplit),
        // @ref LLP 1075.003.000 — the node the app's native code receives.
        "hatch" => Prop(Hatch),
        "closedby" => Prop(Closedby),
        "contextTarget" => Prop(ContextTarget),
        "contextMagnify" => Prop(ContextMagnify),
        // @ref LLP 1021 §5.1 — the popover a node's context menu shows, and its preview row.
        "contextPopover" => Prop(ContextPopover),
        "contextPreview" => Prop(ContextPreview),
        // @ref LLP 1035.006.000 D1, D2 — a tip over the element, and whether its lesson is done.
        "tip" => Prop(Tip),
        "tipMessage" => Prop(TipMessage),
        "tipImage" => Prop(TipImage),
        "tipDone" => Prop(TipDone),
        "emojiPicker" => Prop(EmojiPicker),
        "backgroundMaterial" => Prop(BackgroundMaterial),
        "glassGroup" => Prop(GlassGroup),
        "glassInteractive" => Prop(GlassInteractive),
        "progressiveBlurRadius" => Prop(ProgressiveBlurRadius),
        // The order a trigger's menu shows its rows in (LLP 1115 §2).
        "menuOrder" => Prop(MenuOrder),
        "buttonStyle" => Prop(ButtonStyle),
        "listStyle" => Prop(ListStyle),
        "toolbarPlacement" => Prop(ToolbarPlacement),
        "navigationTabAccessory" => Prop(ToolbarPlacement),
        "retainFocus" => Prop(RetainFocus),
        "focusGuide" => Prop(FocusGuide),
        "-exact-type-select" => Prop(TypeSelect),
        "aria-live" => Prop(AccessibilityLive),
        "aria-busy" => Prop(AccessibilityBusy),
        "aria-atomic" => Prop(AccessibilityAtomic),
        "autofocus" => Prop(Autofocus),
        "action" => Prop(Action),
        "aria-label" => Prop(AccessibilityLabel),
        "-exact-menu" => Prop(MenuPlacement),
        "-exact-menu-remove" => Prop(MenuRemove),
        "-exact-menu-keys" => Prop(MenuKeys),
        "-exact-return-presses" => Prop(ReturnPresses),
        "aria-keyshortcuts" => Prop(AccessibilityKeyShortcuts),
        "aria-description" => Prop(AccessibilityHint),
        "aria-level" => Prop(AccessibilityHeadingLevel),
        "role" => Prop(AccessibilityRole),
        // `markup="markdown"` on a `text` or `textarea`: the host styles the
        // node's own string (LLP 1045 D3). Not CSS; there is none for this.
        "markup" => Prop(Markup),
        "placeholder" => Prop(Placeholder),
        "type" => Prop(Type),
        // HTML's attribute is `inputmode`; the kernel's prop keeps the DOM
        // property's spelling, as the schema does for every prop.
        "inputmode" => Prop(InputMode),
        "enterkeyhint" => Prop(EnterKeyHint),
        "autocomplete" => Prop(Autocomplete),
        "alt" => Prop(AccessibilityLabel),
        "autocapitalize" => Prop(Autocapitalize),
        "autocorrect" => Prop(Autocorrect),
        "spellcheck" => Prop(Spellcheck),
        "-exact-smart-quotes" => Prop(SmartQuotes),
        "-exact-smart-dashes" => Prop(SmartDashes),
        "-exact-text-replacement" => Prop(TextReplacement),
        // The viewport meta's `viewport-fit=cover`, read from the first root
        // (LLP 1008 §9): the layout viewport becomes the whole screen and
        // `env(safe-area-inset-*)` lengths carry the insets.
        "viewport-fit" => Prop(ViewportFit),
        "tab-bar-minimize" => Prop(TabBarMinimize),
        // The status bar's text over this node's screen, from state (LLP 1105).
        "status-bar-style" => Prop(StatusBarStyle),
        "status-bar-animation" => Prop(StatusBarAnimation),
        // The status bar and the home indicator give way to this node's screen.
        "system-bars-hidden" => Prop(SystemBarsHidden),
        // The viewport meta's `interactive-widget`, read from the first root
        // (LLP 1008 §9): `resizes-content` shrinks the layout viewport to a
        // software keyboard's top, so what is pinned to the bottom rises with
        // it, iOS's default (LLP 1116 D2); `resizes-visual`, the web's
        // default and iOS's opt-out, insets the viewport instead.
        "interactive-widget" => Prop(InteractiveWidget),
        "value" => Prop(Value),
        "estimated-item-height" => Prop(EstimatedItemHeight),
        // The row-axis twin (LLP 1070 H2): a virtualized row list's estimate.
        "estimated-item-width" => Prop(EstimatedItemWidth),
        // How many rows a virtualized list builds before its first layout
        // report — a served page's and the first window's (LLP 1010 §6.5).
        "initial-item-count" => Prop(InitialItemCount),
        // History's `scrollRestoration` values (LLP 1070 §4.2): whether a
        // nested list keeps its position across its row's retirement.
        "scroll-restoration" => Prop(ScrollRestoration),
        // Where a virtualized list opens: at its start, or at its end (a
        // transcript), CSS Scroll Snap 2's container-level `scroll-start`.
        "scroll-start" => Prop(ScrollStart),
        // @ref LLP 1145 D4 — how far ahead a virtualized list's edges fire.
        "reach-margin" => Prop(ReachMargin),
        // @ref LLP 1010 §6.11 — the rows a virtualized list keeps mounted.
        "keep-mounted" => Prop(KeepMounted),
        // @ref LLP 1056 D6: a canvas's explicit bitmap size, HTML's
        // `width`/`height` content attributes (Contract's are the CSS box).
        "bitmap-width" => Prop(BitmapWidth),
        "bitmap-height" => Prop(BitmapHeight),
        // LLP 1100 D12a: getContext's settings.
        "color-space" => Prop(ColorSpace),
        "color-type" => Prop(ColorType),
        "scrollTop" => Prop(ScrollTop),
        "scrollLeft" => Prop(ScrollLeft),
        "swipeContent" => Prop(SwipeContent),
        "swipeLeading" => Prop(SwipeLeading),
        "swipeTrailing" => Prop(SwipeTrailing),
        "destructive" => Prop(Destructive),
        "scrollFollowEnd" => Prop(ScrollFollowEnd),
        "refreshing" => Prop(Refreshing),
        "keyboardDismissMode" => Prop(KeyboardDismissMode),
        // @ref LLP 1077 D12 — what a discrete symbol effect plays on.
        "symbolEffectValue" => Prop(SymbolEffectValue),
        "href" => Prop(Href),
        "target" => Prop(Target),
        "springload" => Prop(Springload),
        "draggable" => Prop(Draggable),
        "disabled" => Prop(Disabled),
        "inert" => Prop(Inert),
        "readonly" => InvertedBoolProp(Editable),
        "lang" => Prop(Lang),
        "src" => Prop(Src),
        "sandbox" => Prop(Sandbox),
        // @ref LLP 1020.002 D1, §9 — a top-level guest's own storage, and
        // `WKWebView`'s words under the platform's key (`frames.rs`).
        "partition" => Prop(Partition),
        "apple.allowsBackForwardNavigationGestures" => {
            Prop(AppleAllowsBackForwardNavigationGestures)
        }
        "apple.allowsMagnification" => Prop(AppleAllowsMagnification),
        "apple.inactiveSchedulingPolicy" => Prop(AppleInactiveSchedulingPolicy),
        // The Popover API, by its own names (LLP 1021 D1): a container with `popover` is
        // hidden until its invoker — a `button` whose `popovertarget` names the container's
        // `id` — toggles it; open state is the host's, never the plan's (D2). `aria-checked`
        // is the ARIA state a menu row's dot would hand-draw; a native menu renders it as the
        // platform's checkmark (D3).
        "id" => Prop(Id),
        "popover" => Prop(Popover),
        "interestfor" => Prop(Interestfor),
        "popovertarget" => Prop(Popovertarget),
        "popovertargetaction" => Prop(Popovertargetaction),
        "commandfor" => Prop(Commandfor),
        "command" => Prop(Command),
        "aria-checked" => Prop(AccessibilityChecked),
        // @ref LLP 1039 D6 — vertical tablists retain authored layout.
        "aria-orientation" => Prop(AccessibilityOrientation),
        "aria-controls" => Prop(AccessibilityControls), // LLP 1075.003 §3.7: a tab names its tabpanel.
        // @ref LLP 1141.002 D1 — HTML's link types; on a root tab, `search` names the search tab.
        "rel" => Prop(Rel),
        "aria-activedescendant" => Prop(AccessibilityActiveDescendant),
        "aria-selected" => Prop(AccessibilitySelected),
        "aria-expanded" => Prop(AccessibilityExpanded),
        "aria-pressed" => Prop(AccessibilityPressed),
        "aria-disabled" => Prop(AccessibilityDisabled),
        "aria-modal" => Prop(AccessibilityModal),
        "aria-hidden" => Prop(AccessibilityElementsHidden),
        "aria-invalid" => Prop(AccessibilityInvalid),
        "aria-describedby" => Prop(AccessibilityDescribedBy),
        // ARIA's name by reference: the ids, space-separated,
        // of the elements whose text names this one, before `aria-label`.
        "aria-labelledby" => Prop(AccessibilityLabelledBy),
        // HTML's `tabindex`, no alias (LLP 1088 D7.3): present makes a box
        // focusable, `>= 0` a Tab stop; absent is never `0`.
        "tabindex" => Prop(TabIndex),
        "aria-required" => Prop(AccessibilityRequired),
        "aria-haspopup" => Prop(AccessibilityHasPopup),
        "aria-current" => Prop(AccessibilityCurrent), // a navigation link's page
        "aria-sort" => Prop(AccessibilitySort),
        // @ref LLP 1153 D7 — a table cell's, held to its tag by `tables::check`.
        "colspan" => Prop(ColSpan),
        "rowspan" => Prop(RowSpan),
        "scope" => Prop(Scope),
        // @ref LLP 1116 D8 — a range role's value (`progressbar`, `slider`,
        // `meter`, …), numbers written as HTML writes them (`aria_values`).
        "aria-valuenow" => Prop(AccessibilityValueNow),
        "aria-valuemin" => Prop(AccessibilityValueMin),
        "aria-valuemax" => Prop(AccessibilityValueMax),
        "aria-valuetext" => Prop(AccessibilityValueText),
        // SVG 2 attributes CSS cannot set (LLP 1055 D1/D2), by their SVG names.
        "viewBox" => Prop(ViewBox),
        "preserveAspectRatio" => Prop(PreserveAspectRatio),
        "points" => Prop(Points),
        "d" => Prop(D),
        "pathLength" => Prop(PathLength),
        "fx" => Prop(Fx),
        "fy" => Prop(Fy),
        "fr" => Prop(Fr),
        "gradientUnits" => Prop(GradientUnits),
        "gradientTransform" => Prop(GradientTransform),
        "spreadMethod" => Prop(SpreadMethod),
        "offset" => Prop(Offset),
        "clipPathUnits" => Prop(ClipPathUnits),
        "maskUnits" => Prop(MaskUnits),
        "maskContentUnits" => Prop(MaskContentUnits),
        "patternUnits" => Prop(PatternUnits),
        "patternContentUnits" => Prop(PatternContentUnits),
        "patternTransform" => Prop(PatternTransform),
        "filterUnits" => Prop(FilterUnits),
        "primitiveUnits" => Prop(PrimitiveUnits),
        "in" => Prop(In),
        "in2" => Prop(In2),
        "result" => Prop(Result),
        "stdDeviation" => Prop(StdDeviation),
        "feDx" => Prop(FeDx),
        "feDy" => Prop(FeDy),
        "operator" => Prop(Operator),
        "k1" => Prop(K1),
        "k2" => Prop(K2),
        "k3" => Prop(K3),
        "k4" => Prop(K4),
        "mode" => Prop(Mode),
        "values" => Prop(Values),
        "edgeMode" => Prop(EdgeMode),
        "feRadius" => Prop(FeRadius),
        "tableValues" => Prop(TableValues),
        "slope" => Prop(Slope),
        "intercept" => Prop(Intercept),
        "amplitude" => Prop(Amplitude),
        "exponent" => Prop(Exponent),
        "baseFrequency" => Prop(BaseFrequency),
        "numOctaves" => Prop(NumOctaves),
        "seed" => Prop(Seed),
        "stitchTiles" => Prop(StitchTiles),
        "feScale" => Prop(FeScale),
        "xChannelSelector" => Prop(XChannelSelector),
        "yChannelSelector" => Prop(YChannelSelector),
        "feOrder" => Prop(FeOrder),
        "kernelMatrix" => Prop(KernelMatrix),
        "kernelUnitLength" => Prop(KernelUnitLength),
        "divisor" => Prop(Divisor),
        "bias" => Prop(Bias),
        "targetX" => Prop(TargetX),
        "targetY" => Prop(TargetY),
        "preserveAlpha" => Prop(PreserveAlpha),
        "surfaceScale" => Prop(SurfaceScale),
        "diffuseConstant" => Prop(DiffuseConstant),
        "specularConstant" => Prop(SpecularConstant),
        "specularExponent" => Prop(SpecularExponent),
        "azimuth" => Prop(Azimuth),
        "elevation" => Prop(Elevation),
        "lightX" => Prop(LightX),
        "lightY" => Prop(LightY),
        "lightZ" => Prop(LightZ),
        "pointsAtX" => Prop(PointsAtX),
        "pointsAtY" => Prop(PointsAtY),
        "pointsAtZ" => Prop(PointsAtZ),
        "limitingConeAngle" => Prop(LimitingConeAngle),
        "markerWidth" => Prop(MarkerWidth),
        "markerHeight" => Prop(MarkerHeight),
        "refX" => Prop(RefX),
        "refY" => Prop(RefY),
        "orient" => Prop(Orient),
        "markerUnits" => Prop(MarkerUnits),
        // @ref LLP 1055.000 D11 — SVG text's positions (`x`, `y`, `dx`,
        // `dy` on `text`/`tspan` lower to these) and its alignment.
        "textX" => Prop(TextX),
        "textY" => Prop(TextY),
        "textDx" => Prop(TextDx),
        "textDy" => Prop(TextDy),
        "x1" => Prop(X1),
        "y1" => Prop(Y1),
        "x2" => Prop(X2),
        "y2" => Prop(Y2),
        _ => return None,
    })
}

/// The name an old nickname or DOM camelCase spelling became (LLP 1017 §8.1), so the refusal of
/// `size=13` says `font-size`. Nothing here is accepted; it is only named.
pub fn renamed(old: &str) -> Option<&'static str> {
    Some(match old {
        "size" | "fontSize" => "font-size",
        "weight" | "fontWeight" => "font-weight",
        "fontStyle" => "font-style",
        "fontStretch" => "font-stretch",
        "fontVariationSettings" => "font-variation-settings",
        "fontFeatureSettings" => "font-feature-settings",
        "fontOpticalSizing" => "font-optical-sizing",
        "fontFamily" => "font-family",
        "background" | "backgroundColor" => "background-color",
        "letterSpacing" => "letter-spacing",
        "lineHeight" => "line-height",
        "textAlign" => "text-align",
        "rowGap" => "row-gap",
        "columnGap" => "column-gap",
        "paddingTop" => "padding-top",
        "paddingRight" => "padding-right",
        "paddingBottom" => "padding-bottom",
        "paddingLeft" => "padding-left",
        "marginTop" => "margin-top",
        "marginRight" => "margin-right",
        "marginBottom" => "margin-bottom",
        "marginLeft" => "margin-left",
        "radius" | "borderRadius" => "border-radius",
        "borderWidth" => "border-width",
        "borderTopWidth" => "border-top-width",
        "borderRightWidth" => "border-right-width",
        "borderBottomWidth" => "border-bottom-width",
        "borderLeftWidth" => "border-left-width",
        "borderColor" => "border-color",
        "borderTopColor" => "border-top-color",
        "borderRightColor" => "border-right-color",
        "borderBottomColor" => "border-bottom-color",
        "borderLeftColor" => "border-left-color",
        "minWidth" => "min-width",
        "minHeight" => "min-height",
        "maxWidth" => "max-width",
        "maxHeight" => "max-height",
        "flexShrink" => "flex-shrink",
        "flexBasis" => "flex-basis",
        "wrap" | "flexWrap" => "flex-wrap",
        "flexDirection" => "flex-direction",
        "flexGrow" => "flex-grow",
        "aspectRatio" => "aspect-ratio",
        "dragTimeline" | "drag-timeline" => "-exact-drag-timeline",
        "animationTimeline" => "animation-timeline",
        "animationRange" => "animation-range",
        "animationTrigger" | "animation-trigger" => "-exact-animation-trigger",
        "timelineScope" => "timeline-scope",
        "transformOrigin" => "transform-origin",
        "align" | "alignItems" => "align-items",
        "alignSelf" => "align-self",
        "boxSizing" => "box-sizing",
        "fit" | "objectFit" | "resizeMode" => "object-fit",
        // names for CSS's text rows.
        "numberOfLines" => "line-clamp",
        "ellipsizeMode" => "text-overflow",
        "textTransform" => "text-transform",
        "fontVariant" => "font-variant-numeric",
        // UIKit's shrink-to-fit (LLP 1116.001 D1.4).
        "adjustsFontSizeToFitWidth"
        | "adjustsFontSizeToFit"
        | "minimumScaleFactor"
        | "minimumFontScale" => "-exact-fit",
        "justify" | "justifyContent" => "justify-content",
        "overflowX" => "overflow-x",
        "overflowY" => "overflow-y",
        "zIndex" => "z-index",
        "accessibilityOrientation" => "aria-orientation",
        "label" | "accessibilityLabel" => "aria-label",
        "tabIndex" => "tabindex",
        "hint" | "accessibilityHint" => "aria-description",
        "headingLevel" => "aria-level",
        "inputMode" | "keyboardType" => "inputmode",
        "enterKeyHint" | "returnKeyType" => "enterkeyhint",
        "autoComplete" | "textContentType" | "autoCompleteType" => "autocomplete",
        "viewportFit" | "safeArea" | "safeAreaView" => "viewport-fit",
        "statusBarStyle" | "barStyle" | "StatusBar" => "status-bar-style",
        // UIKit's names for a menu's order.
        "preferredMenuElementOrder" | "menu-order" | "menuElementOrder" => "menuOrder",
        // UIKit's `UIGlassEffect` properties for tint and interaction.
        "background-material-tint" | "backgroundMaterialTint" | "glassTint" | "glass-tint" => {
            "-exact-glass-tint"
        }
        "isInteractive" | "glass-interactive" => "glassInteractive",
        // `hidden`, screen options, UIKit's controller properties, Android's immersive mode.
        "status-bar-hidden"
        | "statusBarHidden"
        | "navigationBarHidden"
        | "autoHideHomeIndicator"
        | "prefersStatusBarHidden"
        | "prefersHomeIndicatorAutoHidden"
        | "immersive" => "system-bars-hidden",
        // Android's view attribute and UIKit's idle timer (LLP 1125 D11).
        "keepScreenOn" | "keep-screen-on" | "idleTimerDisabled" | "keepAwake" | "wakeLock" => {
            "wakelock"
        }
        // The web's call, Android's activity attribute, UIKit's (LLP 1133.029 D1).
        "screenOrientation"
        | "screen-orientation"
        | "lockOrientation"
        | "orientation"
        | "requestedOrientation"
        | "supportedInterfaceOrientations" => "orientationlock",
        "interactiveWidget" | "keyboardAvoidingView" | "keyboardAvoiding" => "interactive-widget",
        "secureTextEntry" => "type",
        "click" | "on-click" | "onClick" | "onPress" | "tap" | "onTap" | "on-tap" => "press",
        "key" | "onKeyDown" => "keydown",
        // Web MIDI's handler properties (LLP 1125 D8).
        "onMIDIMessage" | "onmidimessage" | "midiMessage" => "midimessage",
        "midiInputs" | "midi-inputs" => "midiinputs",
        // LLP 1081 D2: the names Exact invents are spelled `-exact-`.
        "tint-color" => "-exact-tint-color",
        "exit-animation" => "-exact-exit-animation",
        "layout-transition" => "-exact-layout-transition",
        "-exact-press-scale" | "press-scale" => ":active scale",
        "symbol-rendering" => "-exact-symbol-rendering",
        "symbol-palette" => "-exact-symbol-palette",
        "symbol-value" => "-exact-symbol-value",
        "symbol-effect" => "-exact-symbol-effect",
        "press-haptic" => "-exact-press-haptic",
        // LLP 1061 D7: the opacity and colour of the pressed paint.
        "press-opacity" | "activeOpacity" => "-exact-press-opacity",
        "-exact-press-background-color" | "press-background-color" | "underlayColor" => {
            ":active background-color"
        }
        "-exact-press-color" | "press-color" => ":active color",
        "content-transition" => "-exact-content-transition",
        "scroll-edge-effect" => "-exact-scroll-edge-effect",
        "hover-effect" => "-exact-hover-effect",
        "smart-invert" => "-exact-smart-invert",
        // `hitSlop`.
        "hitSlop" | "hit-slop" => "-exact-hit-slop",
        "onChange" | "onChangeText" | "onInput" => "input",
        "className" | "class" | "style" => return None,
        _ => return None,
    })
}
// A list's row-size estimate is the virtualized list's host policy (LLP 1010
// §6.5); the fixed-height windowed list it once also named is deleted (LLP
// 1070 stage 1), so a hint without `virtualized=true` says how to migrate.
pub(crate) fn validate_list(
    tag: &str,
    expanded: &[contract_syntax::Attr],
    span: contract_syntax::Span,
) -> Result<(), super::LowerError> {
    use contract_syntax::Expr;
    let virtualized = tag == "list"
        && expanded
            .iter()
            .any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _)));
    // A virtualized list's first window, and where it opens (its value is
    // checked with the list's, `collection.rs`).
    for name in ["initial-item-count", "scroll-start"] {
        if let Some(a) = expanded.iter().find(|a| a.name == name && !virtualized) {
            let why =
                format!("`{name}` is a virtualized list's; it goes on `list virtualized=true` (a chat's transcript: `contract vocab chat-thread`)");
            return super::err("lower-list-virtualized", why, a.span);
        }
    }
    if let Some(count) = expanded.iter().find(|a| a.name == "initial-item-count") {
        if !matches!(count.value, Expr::Number(n, _) if n.fract() == 0.0 && (1.0..=64.0).contains(&n))
        {
            return super::err(
                "lower-list-height",
                "`initial-item-count` is one literal whole number of rows, 1 to 64",
                count.span,
            );
        }
    }
    if let Some(fixed) = expanded.iter().find(|a| a.name == "item-height") {
        return super::err(
            "lower-list-height",
            "`item-height` was the deleted windowed list's; write `virtualized=true estimated-item-height=N`, which measures every row",
            fixed.span,
        );
    }
    let Some(estimate) = expanded.iter().find(|a| {
        matches!(
            a.name.as_str(),
            "estimated-item-height" | "estimated-item-width"
        )
    }) else {
        return Ok(());
    };
    if tag != "list" {
        return super::err(
            "lower-list-height",
            "row height hints belong on `list`",
            span,
        );
    }
    if !expanded
        .iter()
        .any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _)))
    {
        return super::err(
            "lower-list-virtualized",
            format!("`{}` is a virtualized list's estimate; add `virtualized=true` (the windowed list without it is deleted, LLP 1070)", estimate.name),
            estimate.span,
        );
    }
    // A computed estimate is read again as it changes (LLP 1070); a literal one is positive.
    let positive = match (
        super::values::numeric_literal(&estimate.value),
        &estimate.value,
    ) {
        (Some(n), _) => n.is_finite() && n > 0.0,
        (None, Expr::Str(..) | Expr::Bool(..)) => false,
        _ => true,
    };
    if !positive {
        return super::err(
            "lower-list-height",
            format!(
                "virtualized lists accept one positive `{}`, a literal or a computed number",
                estimate.name
            ),
            estimate.span,
        );
    }
    Ok(())
}
/// The attributes `head` takes, and only `head` (LLP 1048.003 D1).
pub const HEAD_FIELDS: &[&str] = &[
    "title",
    "description",
    "image",
    "canonical",
    "robots",
    "status",
    // LLP 1069.010 D6: the document has unsaved changes (a declared deviation).
    "edited",
];
pub(crate) use crate::spelling::{similar_attr, similar_tag};

/// What Contract calls an HTML element it spells differently.
pub(crate) fn html_tag(name: &str) -> Option<&'static str> {
    Some(match name {
        "div" => "a flex container is `column` or `row`, and a plain box `view`",
        "span" | "b" | "i" => "text is `text`",
        "label" => {
            "a label is `text` beside its field, and the field is named by `aria-label` (or `aria-labelledby` with the text's `id`)"
        }
        "heading" => "a heading is `h1` (to `h6` for the level)",
        "small" | "code" | "pre" | "paragraph" | "subtitle" => {
            "text is `text`, styled by its attributes (`font-size`, `font-family`, `white-space`)"
        }
        "form" => {
            "there is no `form`: a field's Enter is its `submit` (`input … submit=save`), and a `button`'s `press` acts"
        }
        "grid" => "a grid is `view display=\"grid\"` with `grid-template-columns`, or a `column` of `row`s",
        "details" | "summary" => {
            "there is no `details`: keep `open` in state, show the body `if open`, and toggle it from a `button`"
        }
        "hstack" | "vstack" | "stack" | "flex" => "a horizontal stack is `row`, a vertical one `column`",
        "container" | "card" => "a box is `view` (or `column`, `row`), styled by a `style` declared in this file",
        "spacer" => "a spacer is `view flex=1` in a `row` or `column`",
        "divider" => "a divider is `hr`",
        "br" => "a line break is a new `text`, or `\\n` in a string with `white-space=\"pre-line\"`",
        "icon" => "an icon is `image \"symbol:<role>\"`, or an `svg`",
        "img" | "picture" => "an image is `image`",
        "a" => "a link is `link`",
        "title" | "meta" => "a page's title and description are `head title=… description=…`",
        _ => return None,
    })
}

/// Exclusions wrap their parent's text and must be positioned by that parent.
pub(crate) fn check_exclusion(
    tag: &Tag,
    attrs: &[contract_syntax::Attr],
    parent_positioned: bool,
) -> Result<(), crate::LowerError> {
    use contract_syntax::Expr;
    // @ref LLP 1043.000 §3 D1 — dynamic positioning is checked by layout.
    if let Some(wrap) = attrs.iter().find(|a| a.name == "wrap-flow") {
        if matches!(&wrap.value, Expr::Str(v, _) if v == "both") {
            let position = attrs.iter().find(|a| a.name == "position");
            let absolute = tag
                .fixed_styles
                .iter()
                .any(|(id, v)| *id == StyleId::PositionType && *v == "absolute");
            if position.map_or(
                !absolute,
                |a| matches!(&a.value, Expr::Str(v, _) if v != "absolute"),
            ) {
                return crate::err(
                    "lower-attr-value",
                    "`wrap-flow: both` requires `position: absolute` in exact3 v1",
                    wrap.span,
                );
            }
            if !parent_positioned {
                return crate::err(
                    "lower-attr-value",
                    "`wrap-flow: both` wraps its parent's text; give the parent `position: relative`",
                    wrap.span,
                );
            }
        }
    }
    Ok(())
}

/// Host transforms can address a box by its place in the expanded view, not
/// just its attributes (LLP 1074 D1). Regions have no box. Geometry decides
/// which siblings move at runtime, so every possible recipient contains at rest.
pub(crate) fn host_transform_recipients(
    lower: &crate::Lowerer<'_>,
    nodes: &[contract_syntax::Node],
) -> std::collections::BTreeSet<(contract_syntax::Span, u32)> {
    use contract_syntax::{Attr, Expr, Node, Span};
    struct BoxSite {
        key: (Span, u32),
        parent: Option<usize>,
        attrs: Vec<Attr>,
        absolute: bool,
        maybe_absolute: bool,
        scrolls: bool,
        repeated: bool,
    }
    fn collect(
        lower: &crate::Lowerer<'_>,
        nodes: &[Node],
        parent: Option<usize>,
        repeated: bool,
        boxes: &mut Vec<BoxSite>,
    ) {
        for node in nodes {
            match node {
                Node::Element {
                    tag: name,
                    attrs,
                    children,
                    span,
                    instance,
                    ..
                } => {
                    // Normal lowering reports class errors with its other refusals.
                    let mut rows = lower
                        .class_rows(attrs)
                        .ok()
                        .flatten()
                        .map_or_else(Vec::new, |(_, r)| r);
                    rows.extend_from_slice(attrs);
                    let position = rows.iter().rev().find(|a| a.name == "position");
                    let fixed = tag(name).is_some_and(|t| {
                        t.fixed_styles
                            .iter()
                            .any(|(id, v)| *id == StyleId::PositionType && *v == "absolute")
                    });
                    let absolute = position.map_or(
                        fixed,
                        |a| matches!(&a.value, Expr::Str(v, _) if v == "absolute"),
                    );
                    let maybe_absolute =
                        absolute || position.is_some_and(|a| !matches!(&a.value, Expr::Str(_, _)));
                    let scrolls = tag(name).is_some_and(|t| t.node_type.scrolls_by_default())
                        || crate::overflow::Overflow::of(&rows, "visible").may_scroll_y();
                    let index = boxes.len();
                    boxes.push(BoxSite {
                        key: (*span, *instance),
                        parent,
                        attrs: rows,
                        absolute,
                        maybe_absolute,
                        scrolls,
                        repeated,
                    });
                    collect(lower, children, Some(index), false, boxes);
                }
                Node::Use { .. } | Node::Children { .. } => {}
                node => {
                    let repeated = repeated || matches!(node, Node::Each { .. });
                    for list in node.child_lists() {
                        collect(lower, list, parent, repeated, boxes);
                    }
                }
            }
        }
    }
    let mut boxes = Vec::new();
    collect(lower, nodes, None, false, &mut boxes);
    let mut recipients = std::collections::BTreeSet::new();
    for (preview, site) in boxes.iter().enumerate() {
        let Some(target) = site.attrs.iter().find(|a| a.name == "contextTarget") else {
            continue;
        };
        let mut path = Vec::new();
        let mut child = preview;
        let mut panel = false;
        // The authored root is below the host carrier: inspect it too.
        while let Some(parent) = boxes[child].parent {
            path.push((child, parent));
            panel |= boxes[parent].maybe_absolute;
            if boxes[parent].absolute {
                break;
            }
            child = parent;
        }
        if !panel {
            continue;
        }
        for (child, parent) in path {
            // Other instances of this same template are runtime siblings.
            // In a virtual list the flow root also shields its descendants
            // from the generated wrapper that the host transforms.
            if boxes[child].repeated {
                recipients.insert(boxes[child].key);
            }
            for (index, sibling) in boxes.iter().enumerate() {
                if sibling.parent == Some(parent) && index != child {
                    recipients.insert(sibling.key);
                }
            }
        }
        // contextContent(target): the source's child of its nearest scroll
        // ancestor moves too. Literal IDs narrow this exactly; bound IDs may
        // name any authored ID, but never an anonymous, unrelated subtree.
        for (source, candidate) in boxes.iter().enumerate() {
            let Some(id) = candidate.attrs.iter().find(|a| a.name == "id") else {
                continue;
            };
            if matches!((&target.value, &id.value), (Expr::Str(a, _), Expr::Str(b, _)) if a != b) {
                continue;
            }
            let mut child = source;
            while let Some(parent) = boxes[child].parent {
                if boxes[parent].scrolls {
                    recipients.insert(boxes[child].key);
                    break;
                }
                child = parent;
            }
        }
    }
    recipients
}

/// How an element is a flex or grid container, if it is: its tag, or a
/// literal `display` (LLP 1093 §1).
pub(crate) fn flex_container<'a>(tag: &'a str, attrs: &[contract_syntax::Attr]) -> Option<&'a str> {
    let display = attrs
        .iter()
        .rev()
        .find(|a| a.name == "display")
        .and_then(|a| match &a.value {
            contract_syntax::Expr::Str(v, _) => Some(v.as_str()),
            _ => None,
        });
    match display {
        Some("flex" | "grid" | "inline-flex" | "inline-grid") => {
            Some("a `display` of flex or grid")
        }
        Some(_) => None,
        None => matches!(tag, "column" | "row").then_some(tag),
    }
}

/// @ref LLP 1093 §1 — a flex or grid container is never a multi-column one:
/// CSS ignores the rows there, so they are refused rather than dropped.
pub(crate) fn multicol_on_flex(
    tag: &str,
    a: &contract_syntax::Attr,
) -> Result<(), crate::LowerError> {
    let multicol = matches!(
        a.name.as_str(),
        "columns"
            | "column-count"
            | "column-width"
            | "column-fill"
            | "column-rule"
            | "column-rule-width"
            | "column-rule-style"
            | "column-rule-color"
    );
    if multicol {
        return crate::err("lower-attr-tag", format!("`{}` makes a block a multi-column container, and `{tag}` makes a flex or grid container, where CSS ignores it; write `view` (a block) for columns", a.name), a.span);
    }
    Ok(())
}

impl crate::Lowerer<'_> {
    /// @ref LLP 1115 §3, LLP 1115.000 D3.5 — a link's unsaid colour is the
    /// platform's link role (the tint on iOS, `linkColor` on macOS, the
    /// accent on the web), as the UA's `a:link` is: a run with an `href` in
    /// its paragraph, and a block `link` of text (a `tel:` or `mailto:`
    /// value, a "Learn more"), which a hand-built screen draws in the tint.
    /// A `link` holding a row or a column, or given a `role`, is its
    /// author's row or button and keeps inheriting. Pushed before the
    /// author's rows, so a `color` on the link, the run or a class wins. A
    /// terminal entry's block link is left as it is: what a terminal shows
    /// for a link is the terminal's to decide.
    ///
    /// An `href` that turns out empty is no link (`Props::link` is how a
    /// host reads the value), so the row follows the value: a computed
    /// `href` chooses between the role and `inherit` as it changes, and a
    /// written `href=""` gets no row. A package that writes `href=r.href`
    /// on every run of a paragraph, empty for plain prose, then colours
    /// only its links.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn link_color(
        &mut self,
        tag: &str,
        parent_tag: Option<&str>,
        attrs: &[contract_syntax::Attr],
        children: &[contract_syntax::Node],
        scope: &crate::Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) {
        use contract_syntax::Expr;
        let Some(chosen) = self.link_colour(tag, parent_tag, attrs, children) else {
            return;
        };
        let link = match &chosen {
            Expr::Str(word, _) if word == "LinkText" => self.fixed(true, "LinkText"),
            // A value the attribute's own lowering refuses is said there.
            _ => match self.expr_code(&chosen, scope, locals) {
                Ok(code) => code,
                Err(_) => return,
            },
        };
        bindings.push(crate::style_row(StyleId::TextColor, link, crate::IMPLIED));
    }

    /// The colour a link's text takes when its author writes none: `LinkText`,
    /// or `inherit` where its computed target is empty; `None` for a node that
    /// is no link's text (a state part's base, LLP 1121 D8, reads it too).
    pub(crate) fn link_colour(
        &self,
        tag: &str,
        parent_tag: Option<&str>,
        attrs: &[contract_syntax::Attr],
        children: &[contract_syntax::Node],
    ) -> Option<contract_syntax::Expr> {
        use contract_syntax::{BinOp, Expr, Node, TemplatePart};
        // Texts, their emphasis and images alone, an `if` or a `for` of
        // them included.
        fn words(node: &Node) -> bool {
            match node {
                Node::Element { tag, .. } => {
                    paragraph(tag) || matches!(tag.as_str(), "strong" | "em" | "image")
                }
                Node::Use { .. } | Node::Children { .. } => false,
                node => node.children().all(words),
            }
        }
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        let href = attrs.iter().rev().find(|a| a.name == "href");
        let run = tag == "text" && parent_tag.is_some_and(paragraph) && href.is_some();
        let block = tag == "link"
            && self.profile != crate::Profile::Terminal
            && !has("role")
            && !children.is_empty()
            && children.iter().all(words);
        if !(run || block) {
            return None;
        }
        let span = href.map_or(contract_syntax::Span::default(), |a| a.value.span());
        let word = |w: &str| Expr::Str(w.into(), span);
        Some(match href.map(|a| &a.value) {
            Some(Expr::Str(to, _)) if to.is_empty() => return None,
            // A written target, a `path(...)` route URL, a template with words of its own,
            // or a block `link` that is its `press`: a link whatever happens.
            None | Some(Expr::Str(..)) => word("LinkText"),
            Some(Expr::Call(name, _, _)) if name == "path" => word("LinkText"),
            Some(Expr::Template(parts, _))
                if parts
                    .iter()
                    .any(|p| matches!(p, TemplatePart::Text(t) if !t.is_empty())) =>
            {
                word("LinkText")
            }
            Some(to) => {
                let empty = Expr::Binary(BinOp::Eq, Box::new(to.clone()), Box::new(word("")), span);
                Expr::Ternary(
                    Box::new(empty),
                    Box::new(word("inherit")),
                    Box::new(word("LinkText")),
                    span,
                )
            }
        })
    }
}
