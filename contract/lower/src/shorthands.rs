//! CSS shorthands project literal choices into existing longhand bindings.
use super::*;
use contract_syntax::TemplatePart;
use exact_kernel::style::parse_css_number as css_number;
use exact_kernel::style::sides as box_sides;

/// The shorthand's longhands, in component order.
pub(crate) fn rows(name: &str) -> &'static [StyleId] {
    use StyleId::*;
    match name {
        "border" => &[
            BorderWidthTop,
            BorderStyleTop,
            BorderColorTop,
            BorderWidthRight,
            BorderStyleRight,
            BorderColorRight,
            BorderWidthBottom,
            BorderStyleBottom,
            BorderColorBottom,
            BorderWidthLeft,
            BorderStyleLeft,
            BorderColorLeft,
        ],
        "border-top" => &[BorderWidthTop, BorderStyleTop, BorderColorTop],
        "border-right" => &[BorderWidthRight, BorderStyleRight, BorderColorRight],
        "border-bottom" => &[BorderWidthBottom, BorderStyleBottom, BorderColorBottom],
        "border-left" => &[BorderWidthLeft, BorderStyleLeft, BorderColorLeft],
        "text-decoration" => &[
            TextDecorationLine,
            TextDecorationStyle,
            TextDecorationColor,
            TextDecorationThickness,
        ],
        ":focus-visible outline" => &[OutlineWidth, OutlineStyle, OutlineColor],
        // @ref LLP 1093 §1
        "columns" => &[ColumnWidth, ColumnCount],
        "column-rule" => &[ColumnRuleWidth, ColumnRuleStyle, ColumnRuleColor],
        "column-count" => &[ColumnCount],
        "column-rule-width" => &[ColumnRuleWidth],
        // LLP 1115.000 D12.2: only what it writes; the style's weight and
        // leading are the kernel's, per platform (`fontShorthand`).
        "font" => &[FontStyle, FontSize],
        // CSS Inline Layout 3 §4: one row holds both edges (`cap-alphabetic`
        // for CSS's `cap alphabetic`); `text-box` is trim, then edge.
        "text-box-edge" => &[TextBoxEdge],
        "text-box" => &[TextBoxTrim, TextBoxEdge],
        // CSS Inline Layout 3 §4: `alignment-baseline` and `baseline-shift`.
        "vertical-align" => &[VerticalAlign, BaselineShift],
        // @ref LLP 1057.003 D5 — Scroll-driven Animations 1 §2.2.4, §3.2.4.
        "scroll-timeline" => &[ScrollTimelineName, ScrollTimelineAxis],
        "view-timeline" => &[ViewTimelineName, ViewTimelineAxis, ViewTimelineInset],
        // @ref LLP 1123 D4 — the regions and edges, then `align`'s alignment.
        "-exact-safe-area-ignore" => &[SafeAreaIgnore, SafeAreaIgnoreAlign],
        // @ref LLP 1123 D12 — one row, its grammar checked here.
        "-exact-safe-area-bar" => &[SafeAreaBar],
        // @ref LLP 1123 D13 — whether reach is automatic, then its edges; and the
        // extension, one row, its grammar checked here.
        "-exact-safe-area-reach" => &[SafeAreaReach, SafeAreaReachEdges],
        "-exact-safe-area-extend" => &[SafeAreaExtend],
        // @ref LLP 1123 D14 — the edges that are soft, then those that are hard.
        "-exact-scroll-edge-effect-style" => &[ScrollEdgeEffectSoft, ScrollEdgeEffectHard],
        _ => unreachable!("known shorthand"),
    }
}

pub(crate) fn component(value: &Expr, name: &str, index: usize) -> Result<Expr, LowerError> {
    component_checked(value, name, index, &|_, _| false)
}

pub(crate) fn component_checked(
    value: &Expr,
    name: &str,
    index: usize,
    is_authored: &dyn Fn(Span, &str) -> bool,
) -> Result<Expr, LowerError> {
    let mut out = value.clone();
    // A longhand whose keywords the row does not hold: a literal keyword
    // becomes its number, anything else is the row's own value.
    let longhand = matches!(name, "column-count" | "column-rule-width");
    match &mut out {
        // An unset arm of a conditional class clears each expanded longhand.
        Expr::None(_) => {}
        Expr::Str(text, span) if longhand => {
            out = columns_longhand_checked(name, text, *span, is_authored(*span, text))?;
        }
        Expr::Str(text, span) if name == "vertical-align" => {
            out = vertical_align_checked(text, *span, is_authored(*span, text))?[index].clone();
        }
        Expr::Number(n, span) if name == "vertical-align" => {
            out = if index == 0 {
                Expr::Str("baseline".into(), *span)
            } else {
                Expr::Number(*n, *span)
            };
        }
        Expr::Str(text, span) if name == "font" => out = font(text, *span)?[index].clone(),
        Expr::Str(text, span) if name == "-exact-safe-area-ignore" => {
            out = Expr::Str(safe_area_ignore(text, *span)?[index].clone(), *span);
        }
        Expr::Str(text, span) if name == "-exact-safe-area-bar" => {
            out = Expr::Str(safe_area_bar(text, *span)?, *span);
        }
        Expr::Str(text, span) if name == "-exact-scroll-edge-effect-style" => {
            out = Expr::Str(scroll_edge_effect_style(text, *span)?[index].clone(), *span);
        }
        Expr::Str(text, span) if name == "-exact-safe-area-reach" => {
            out = Expr::Str(safe_area_reach(text, *span)?[index].clone(), *span);
        }
        Expr::Str(text, span) if name == "-exact-safe-area-extend" => {
            out = Expr::Str(safe_area_extend(text, *span)?, *span);
        }
        Expr::Str(text, span) if name.ends_with("-timeline") => {
            out = Expr::Str(timeline(name, text, *span)?[index].clone(), *span);
        }
        Expr::Number(_, span) if name == "font" => return font("", *span).map(|_| out),
        Expr::Number(n, span) if name == "column-count" && *n < 1.0 => {
            return err(
                "lower-attr-value",
                "`column-count` is a positive integer or `auto`",
                *span,
            );
        }
        _ if longhand
            && !matches!(
                value,
                Expr::Ternary(..) | Expr::Match { .. } | Expr::Let { .. } | Expr::Typed(..)
            ) => {}
        Expr::Str(text, span) if name == "columns" => {
            out = columns(text, *span)?[index].clone();
        }
        Expr::Str(text, span) if name == "text-box-edge" || name == "text-box" => {
            // `text-box-edge`'s one row is the shorthand's second.
            let i = if name == "text-box-edge" { 1 } else { index };
            out = Expr::Str(text_box(name, text, *span)?[i].clone(), *span);
        }
        Expr::Ternary(_, yes, no, _) => {
            **yes = component_checked(yes, name, index, is_authored)?;
            **no = component_checked(no, name, index, is_authored)?;
        }
        Expr::Match { some, none, .. } => {
            **some = component_checked(some, name, index, is_authored)?;
            **none = component_checked(none, name, index, is_authored)?;
        }
        Expr::Let { body, .. } => **body = component_checked(body, name, index, is_authored)?,
        // A literal given to an inline `enum<…>` prop, which expansion ascribes.
        Expr::Typed(inner, ..) => out = component_checked(inner, name, index, is_authored)?,
        Expr::Str(text, span) => {
            let authored_ok = is_authored(*span, text);
            if name == "text-decoration" {
                out = Expr::Str(decoration(text, *span, authored_ok)?[index].clone(), *span);
            } else if name == ":focus-visible outline" {
                out = Expr::Str(outline::parse(text, *span)?[index].clone(), *span);
            } else {
                let part = border_checked(name, text, *span, authored_ok)?[index % 3].clone();
                // A named width (`-exact-hairline`) stays its name: the kernel resolves it.
                out = if index.is_multiple_of(3)
                    && exact_kernel::style::relative::named_length(&part).is_none()
                {
                    let pt = part.ends_with("pt");
                    let value: f64 = part
                        .strip_suffix("px")
                        .or_else(|| part.strip_suffix("pt"))
                        .unwrap_or(&part)
                        .parse()
                        .unwrap();
                    Expr::Number(value * if pt { 4.0 / 3.0 } else { 1.0 }, *span)
                } else {
                    Expr::Str(part, *span)
                };
            }
        }
        // A number where CSS writes a shorthand string (authoring bench: `border=0`, three builders).
        // Names the literal, not the attribute: it may be one arm of a choice.
        Expr::Number(n, span) => {
            let width = name.starts_with("border") && *n >= 0.0 && (*n as f32).is_finite();
            let like = match (width, *n == 0.0) {
                (true, true) => ", so write `\"0\"`".to_string(),
                (true, false) => format!(", as CSS writes it: `\"{n}px solid -exact-separator\"`"),
                _ => ", as CSS writes it".to_string(),
            };
            return err(
                "lower-css-shorthand",
                format!("`{name}`: `{n}` is a number, and a CSS shorthand is a string{like}"),
                *span,
            );
        }
        _ => {
            return err(
                "lower-css-shorthand",
                format!("`{name}` takes a literal CSS shorthand or a choice of literals; computed strings cannot be split into longhands"),
                value.span(),
            );
        }
    }
    Ok(out)
}

/// `scroll-timeline: <name> <axis>?` and `view-timeline: <name> [<axis> ||
/// <inset>]?` (one timeline; a list is refused), into their longhands; an
/// omitted axis is `block` and an omitted inset `auto`. The name and inset
/// are the kernel's to check.
fn timeline(name: &str, text: &str, span: Span) -> Result<Vec<String>, LowerError> {
    let refuse = |why: &str| {
        let example = if name == "view-timeline" {
            "--card x 10px"
        } else {
            "--cols x"
        };
        err(
            "lower-css-shorthand",
            format!("`{name}`: {why}; write a name, then an optional axis, e.g. `{example}`"),
            span,
        )
    };
    if text.contains(',') {
        return refuse("one timeline per node, not a list");
    }
    let words = words(text);
    let Some((first, rest)) = words.split_first() else {
        return refuse("an empty value");
    };
    let is_axis =
        |w: &str| exact_kernel::TimelineAxis::from_name(&w.to_ascii_lowercase()).is_some();
    let axes: Vec<usize> = (0..rest.len()).filter(|&i| is_axis(rest[i])).collect();
    let axis = match axes[..] {
        [] => "block".to_string(),
        // `<axis> || <inset>`: the axis before or after the inset.
        [i] if i == 0 || i == rest.len() - 1 => rest[i].to_ascii_lowercase(),
        _ => return refuse("one axis, before or after the inset"),
    };
    let others: Vec<&str> = (0..rest.len())
        .filter(|i| !axes.contains(i))
        .map(|i| rest[i])
        .collect();
    let mut out = vec![first.to_string(), axis];
    match (name, others.len()) {
        ("view-timeline", 0) => out.push("auto".into()),
        ("view-timeline", 1 | 2) => out.push(others.join(" ")),
        (_, 0) => {}
        _ => return refuse("more than a name and an axis"),
    }
    Ok(out)
}

/// `vertical-align`'s two rows (LLP 1011.002 D3): a keyword and no shift,
/// or `baseline` raised by a length.
fn vertical_align_checked(
    text: &str,
    span: Span,
    authored_ok: bool,
) -> Result<[Expr; 2], LowerError> {
    let word = text.trim().to_ascii_lowercase();
    if matches!(
        word.as_str(),
        "baseline" | "middle" | "text-top" | "text-bottom"
    ) {
        return Ok([Expr::Str(word, span), Expr::Number(0.0, span)]);
    }
    if matches!(word.as_str(), "sub" | "super" | "top" | "bottom" | "center") {
        return err(
            "lower-css-shorthand",
            format!("`vertical-align: {word}` is not implemented; an image in text takes `baseline`, `middle`, `text-top`, `text-bottom` or a length"),
            span,
        );
    }
    if word.contains('%')
        || crate::lower_cache::check_style(
            StyleId::BaselineShift,
            &exact_kernel::StyleValue::Text(word.as_str().into()),
        )
        .is_err()
    {
        if let Some(e) = crate::theme::vertical_align_missing_token(text, span, authored_ok) {
            return Err(e);
        }
        return err(
            "lower-css-shorthand",
            format!("`vertical-align` takes `baseline`, `middle`, `text-top`, `text-bottom` or a length such as `-0.2em`, not `{text}`"),
            span,
        );
    }
    Ok([Expr::Str("baseline".into(), span), Expr::Str(word, span)])
}

fn words(text: &str) -> Vec<&str> {
    let mut depth = 0;
    text.split(|c: char| {
        if c == '(' {
            depth += 1;
        }
        if c == ')' {
            depth -= 1;
        }
        c.is_ascii_whitespace() && depth == 0
    })
    .filter(|s| !s.is_empty())
    .collect()
}

fn border_checked(
    name: &str,
    text: &str,
    span: Span,
    authored_ok: bool,
) -> Result<[String; 3], LowerError> {
    let [width, style, color] = border_parts_checked(name, text, span, authored_ok)?;
    Ok([
        width.unwrap_or("3px".into()),
        style.unwrap_or("none".into()),
        color.unwrap_or("currentcolor".into()),
    ])
}

/// Authored components before the shorthand resets its omitted longhands.
pub(crate) fn border_parts(
    name: &str,
    text: &str,
    span: Span,
) -> Result<[Option<String>; 3], LowerError> {
    border_parts_checked(name, text, span, false)
}

fn border_parts_checked(
    name: &str,
    text: &str,
    span: Span,
    authored_ok: bool,
) -> Result<[Option<String>; 3], LowerError> {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    let mut unknowns: Vec<&str> = Vec::new();
    for word in words(text) {
        let lower = word.to_ascii_lowercase();
        // A border paints `inset`; a column rule does not (LLP 1093 §1).
        let rule = name == "column-rule";
        if matches!(lower.as_str(), "none" | "hidden" | "solid")
            || (!rule && matches!(lower.as_str(), "inset" | "dotted" | "dashed"))
        {
            if style.replace(lower).is_some() {
                return err(
                    "lower-css-shorthand",
                    format!("`{name}` has more than one line style"),
                    span,
                );
            }
        } else if matches!(
            lower.as_str(),
            "double" | "groove" | "ridge" | "outset" | "dotted" | "dashed" | "inset"
        ) {
            let supported = if rule {
                "none, hidden and solid"
            } else {
                "none, hidden, solid, inset, dotted and dashed"
            };
            return err("lower-css-shorthand", format!("CSS line style `{word}` in `{name}` is not implemented by native painters; supported styles are {supported}"), span);
        } else if matches!(lower.as_str(), "thin" | "medium" | "thick")
            // @ref LLP 1115.000 D10.3 — one device pixel, by name.
            || exact_kernel::style::relative::named_length(word).is_some()
            || css_number(
                word.strip_suffix("px")
                    .or_else(|| word.strip_suffix("pt"))
                    .unwrap_or(word),
            )
            .is_some_and(|x| {
                x >= 0.0 && (x as f32).is_finite() && (x == 0.0 || word.ends_with(['x', 't']))
            })
        {
            let value = match lower.as_str() {
                "thin" => "1px",
                "medium" => "3px",
                "thick" => "5px",
                _ => word,
            };
            if width.replace(value.into()).is_some() {
                return err(
                    "lower-css-shorthand",
                    format!("`{name}` has more than one line width"),
                    span,
                );
            }
        } else if crate::lower_cache::check_style(
            StyleId::BorderColorTop,
            &exact_kernel::StyleValue::Text(word.into()),
        )
        .is_ok()
        {
            if color.replace(word.into()).is_some() {
                return err(
                    "lower-css-shorthand",
                    format!("`{name}` has more than one color"),
                    span,
                );
            }
        } else {
            unknowns.push(word);
        }
    }
    if let Some(&word) = unknowns.first() {
        // @ref LLP 1116.014 D1 — a role meant is named first.
        if let Some(edit) = crate::edits::role_hint(word, true) {
            let edit = edit.shifted(text.find(word).unwrap_or(0));
            return err("lower-css-shorthand", edit.lead(name, text), span);
        }
        if let Some(e) = crate::theme::shorthand_unknown_token(
            name,
            text,
            span,
            width.is_none(),
            color.is_none(),
            &unknowns,
            authored_ok,
        ) {
            return Err(e);
        }
        return err(
            "lower-css-shorthand",
            format!("`{word}` is not an admitted `{name}` width, style or color; widths are nonnegative px/pt lengths, `-exact-hairline` or thin/medium/thick"),
            span,
        );
    }
    if text.trim().is_empty() {
        return err(
            "lower-css-shorthand",
            format!("`{name}` needs a width, style or color"),
            span,
        );
    }
    Ok([width, style, color])
}

// `columns`: `<column-width> || <column-count>`, each `auto` when not given.
fn columns(text: &str, span: Span) -> Result<[Expr; 2], LowerError> {
    let mut width = None;
    let mut count = None;
    let mut autos = 0;
    let parts = words(text);
    for word in &parts {
        if *word == "auto" {
            autos += 1;
        } else if let Ok(n) = word.parse::<u16>() {
            if n == 0 || count.replace(n).is_some() {
                return err(
                    "lower-css-shorthand",
                    "`columns` takes one positive column count",
                    span,
                );
            }
        } else if !word.ends_with('%') && width.is_none() {
            width = Some(match css_number(word.strip_suffix("px").unwrap_or(word)) {
                Some(n) if n >= 0.0 => Expr::Number(n, span),
                _ => Expr::Str((*word).into(), span),
            });
        } else {
            return err("lower-css-shorthand", format!("`{word}` is not a column width (a length) or count (a positive integer) for `columns`"), span);
        }
    }
    if parts.is_empty()
        || parts.len() > 2
        || autos + width.is_some() as usize + count.is_some() as usize != parts.len()
    {
        return err(
            "lower-css-shorthand",
            "`columns` is `<column-width> || <column-count>`, each `auto` when left out",
            span,
        );
    }
    Ok([
        width.unwrap_or_else(|| Expr::Str("auto".into(), span)),
        Expr::Number(f64::from(count.unwrap_or(0)), span),
    ])
}

// `column-count` or `column-rule-width` as a literal: its row's number.
fn columns_longhand_checked(
    name: &str,
    text: &str,
    span: Span,
    authored_ok: bool,
) -> Result<Expr, LowerError> {
    let word = text.trim();
    let n = match (name, word) {
        ("column-count", "auto") => Some(0.0),
        ("column-count", _) => word.parse::<u16>().ok().filter(|n| *n > 0).map(f64::from),
        (_, "thin") => Some(1.0),
        (_, "medium") => Some(3.0),
        (_, "thick") => Some(5.0),
        _ => css_number(word.strip_suffix("px").unwrap_or(word)).filter(|n| *n >= 0.0),
    };
    match n {
        Some(n) => Ok(Expr::Number(n, span)),
        None if name == "column-count" => err(
            "lower-attr-value",
            format!("`column-count=\"{text}\"`: a positive integer or `auto`"),
            span,
        ),
        None => {
            if let Some(e) = crate::theme::column_rule_width_missing_token(text, span, authored_ok)
            {
                return Err(e);
            }
            err(
                "lower-attr-value",
                format!(
                    "`column-rule-width=\"{text}\"`: a length in px, or `thin`, `medium` or `thick`"
                ),
                span,
            )
        }
    }
}

/// `font`: a platform text style only (LLP 1115 D3), or a clear
/// ([`font_clear`]): a `normal` style and the style's size, which the kernel
/// reads from the platform's ramp at the root font size. Its weight and leading are the style's on each platform
/// (LLP 1115.000 D12.2): the node is marked `fontShorthand`, so the kernel
/// gives them as the shorthand resets them, beating an inherited value. The
/// family stays what it was.
fn font(text: &str, span: Span) -> Result<[Expr; 2], LowerError> {
    use exact_kernel::{style::relative::text_style, TEXT_STYLES};
    if let Some(keyword) = font_clear(text) {
        return Ok([
            Expr::Str(keyword.into(), span),
            Expr::Str(keyword.into(), span),
        ]);
    }
    let Some(id) = text_style(text) else {
        let names: Vec<String> = TEXT_STYLES
            .iter()
            .map(|s| format!("`-exact-{}`", s.name))
            .collect();
        return err(
            "lower-css-shorthand",
            format!("`font` takes a platform text style ({}, or WebKit's `-apple-system-*` spelling); anything else is its longhands, `font-size`, `font-weight`, `font-style`, `line-height`", names.join(", ")),
            span,
        );
    };
    let style = &TEXT_STYLES[usize::from(id)];
    Ok([
        Expr::Str("normal".into(), span),
        Expr::Str(format!("-exact-{}", style.name), span),
    ])
}

/// `font="inherit"` (or `unset`, the same on these inherited rows): every longhand
/// the shorthand sets or resets takes its parent's value (CSS Fonts 4 §2.8,
/// CSS Cascade 4 §7.3), as the common reset's `button { font: inherit }` has a
/// control's text match the text around it. A platform control's start stops
/// only rows the author did not write (LLP 1104 D4).
fn font_clear(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_lowercase().as_str() {
        "inherit" => Some("inherit"),
        "unset" => Some("unset"),
        _ => None,
    }
}

const FONT_LONGHANDS: &[StyleId] = &[
    StyleId::FontStyle,
    StyleId::FontWeight,
    StyleId::FontStretch,
    StyleId::FontSize,
    StyleId::LineHeight,
    StyleId::FontFamily,
    StyleId::FontVariationSettings,
    StyleId::FontOpticalSizing,
    StyleId::FontFeatureSettings,
    StyleId::FontVariantNumeric,
    StyleId::FontVariantLigatures,
];

/// `text-box` (`normal`, or a trim and an edge in either order, each
/// optional, Inline Layout 3 §4) or `text-box-edge` (`auto`, `text`, or an
/// over edge then an under edge): the trim and the edge as their rows spell
/// them, by CSS's grammar. A lone `cap` or `ex` is not an edge (CSS needs its
/// under edge: `cap text`). A shorthand with no trim trims both ends; with no
/// edge, its edge is `auto`.
/// `-exact-safe-area-ignore: <regions>? <edges>? [align <alignment>]?` as its
/// two rows (LLP 1123 D4): the regions and edges, and the alignment, `none`
/// without `align`. With `align` alone it takes both regions on every edge,
/// as naming neither does; each row's own parser checks its words.
fn safe_area_ignore(text: &str, span: Span) -> Result<[String; 2], LowerError> {
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    let Some(at) = words.iter().position(|w| *w == "align") else {
        return Ok([text.trim().to_string(), "none".to_string()]);
    };
    let [alignment] = words[at + 1..] else {
        return err(
            "lower-attr-value",
            "`-exact-safe-area-ignore`'s `align` takes one alignment, last: `center`, `top`, `bottom`, `leading`, `trailing` or a corner such as `top-leading`",
            span,
        );
    };
    let regions = match words[..at].join(" ") {
        taken if taken.is_empty() => "container keyboard".to_string(),
        taken => taken,
    };
    Ok([regions, alignment.to_string()])
}

/// `-exact-safe-area-bar: none | <edge> [edge-effect] [region]` (LLP 1123
/// D12), in that order: the row's keywords accept any set, and a bar names
/// exactly one edge.
fn safe_area_bar(text: &str, span: Span) -> Result<String, LowerError> {
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    let edge = ["top", "right", "bottom", "left", "start", "end"];
    let flags = ["edge-effect", "region"];
    let ordered = |rest: &[&str]| {
        let at: Vec<usize> = rest
            .iter()
            .filter_map(|w| flags.iter().position(|f| f == w))
            .collect();
        at.len() == rest.len() && at.windows(2).all(|p| p[0] < p[1])
    };
    match words.as_slice() {
        ["none"] => Ok("none".into()),
        [e, rest @ ..] if edge.contains(e) && ordered(rest) => Ok(words.join(" ")),
        _ => err(
            "lower-attr-value",
            "`-exact-safe-area-bar` is `none` or one edge (`top`, `right`, `bottom`, `left`, `start` or `end`), then `edge-effect` and `region` if wanted, in that order: e.g. `bottom edge-effect`",
            span,
        ),
    }
}

/// Whether `words` are an `<edges>` set (LLP 1123 D13, D14): at least one of
/// `top`, `right`, `bottom`, `left`, `start` and `end`, each once.
fn edge_set(words: &[&str]) -> bool {
    let edge = ["top", "right", "bottom", "left", "start", "end"];
    !words.is_empty()
        && words.iter().all(|w| edge.contains(w))
        && words
            .iter()
            .enumerate()
            .all(|(i, w)| !words[..i].contains(w))
}

/// `unset` for each of a shorthand's `rows`, where the value is that alone.
fn unset<const N: usize>(text: &str) -> Option<[String; N]> {
    text.trim()
        .eq_ignore_ascii_case("unset")
        .then(|| std::array::from_fn(|_| "unset".to_string()))
}

/// `-exact-scroll-edge-effect-style: [<edges> [automatic | soft | hard]]#` as its
/// two rows (LLP 1123 D14), the soft edges and the hard ones, as UIKit holds a
/// style for each edge: each item's edges in its style's row, an edge in
/// neither automatic, each edge named once across the list.
fn scroll_edge_effect_style(text: &str, span: Span) -> Result<[String; 2], LowerError> {
    if let Some(rows) = unset(text) {
        return Ok(rows);
    }
    let refuse = || {
        err(
            "lower-attr-value",
            "`-exact-scroll-edge-effect-style` is a list of edges, each named once across it, each item ending in a style, `automatic`, `soft` or `hard`: e.g. `top bottom soft` or `top soft, bottom hard`",
            span,
        )
    };
    let (mut soft, mut hard, mut automatic, mut named) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for item in text.split(',') {
        let words: Vec<&str> = item.split_ascii_whitespace().collect();
        let Some((style, edges)) = words.split_last() else {
            return refuse();
        };
        if !edge_set(edges) || edges.iter().any(|e| named.contains(e)) {
            return refuse();
        }
        named.extend_from_slice(edges);
        match *style {
            "soft" => soft.extend_from_slice(edges),
            "hard" => hard.extend_from_slice(edges),
            "automatic" => automatic.extend_from_slice(edges),
            _ => return refuse(),
        }
    }
    // Refuse `automatic` on `start` or `end` beside a style on `left` or `right`: the rows hold an
    // automatic edge as one in neither set, so it could not take the edge from the physical name
    let has = |edges: &[&str], names: [&str; 2]| edges.iter().any(|e| names.contains(e));
    if has(&automatic, ["start", "end"])
        && (has(&soft, ["left", "right"]) || has(&hard, ["left", "right"]))
    {
        return err(
            "lower-attr-value",
            "`-exact-scroll-edge-effect-style` cannot hold `automatic` on `start` or `end` beside `soft` or `hard` on `left` or `right`: name the automatic edge `left` or `right`, or the styled one `start` or `end`",
            span,
        );
    }
    let set = |edges: &[&str]| {
        if edges.is_empty() {
            "none".to_string()
        } else {
            edges.join(" ")
        }
    };
    Ok([set(&soft), set(&hard)])
}

/// `-exact-safe-area-reach: auto | none | <edges>` as its two rows (LLP 1123
/// D13): `auto`, or `edges` with the edges named, none for `none`.
fn safe_area_reach(text: &str, span: Span) -> Result<[String; 2], LowerError> {
    if let Some(rows) = unset(text) {
        return Ok(rows);
    }
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    match words.as_slice() {
        ["auto"] => Ok(["auto".into(), "none".into()]),
        ["none"] => Ok(["edges".into(), "none".into()]),
        edges if edge_set(edges) => Ok(["edges".into(), edges.join(" ")]),
        _ => err(
            "lower-attr-value",
            "`-exact-safe-area-reach` is `auto`, `none`, or the edges it reaches on, each once: e.g. `top bottom`",
            span,
        ),
    }
}

/// `-exact-safe-area-extend: none | <edges>` (LLP 1123 D13): the edges, each
/// once. The host places the extension by hand at the box, so no placement
/// word is taken.
fn safe_area_extend(text: &str, span: Span) -> Result<String, LowerError> {
    if text.trim().eq_ignore_ascii_case("unset") {
        return Ok("unset".into());
    }
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    if words == ["none"] || edge_set(&words) {
        return Ok(words.join(" "));
    }
    if words.contains(&"manual") {
        return err(
            "lower-attr-value",
            "`-exact-safe-area-extend` takes no `manual`: the host always places the extension at the box's final frame (LLP 1123 D13). Name the edges alone: e.g. `top bottom`",
            span,
        );
    }
    err(
        "lower-attr-value",
        "`-exact-safe-area-extend` is `none`, or the edges it extends on, each once: e.g. `bottom` or `top bottom`",
        span,
    )
}

fn text_box(name: &str, text: &str, span: Span) -> Result<[String; 2], LowerError> {
    let refuse = |why: String| {
        err(
            "lower-css-shorthand",
            format!("`{name}`: {why}; write e.g. `trim-both cap alphabetic`"),
            span,
        )
    };
    let words: Vec<String> = words(text).iter().map(|w| w.to_ascii_lowercase()).collect();
    if words.is_empty() {
        return refuse("an empty value".into());
    }
    if name == "text-box" && words.len() == 1 && words[0] == "normal" {
        return Ok(["none".into(), "auto".into()]);
    }
    if let Some(w) = words.iter().find(|w| w.starts_with("ideographic")) {
        return err(
            "lower-css-shorthand",
            format!("`{name}`: `{w}` edges are not implemented; use text, cap, ex or alphabetic"),
            span,
        );
    }
    let is_trim = |w: &str| matches!(w, "none" | "trim-start" | "trim-end" | "trim-both");
    let mut trim = None;
    let mut edge: Vec<&str> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if name == "text-box" && is_trim(w) {
            // The trim stands before or after the edge's words, never between.
            if trim.is_some() || (!edge.is_empty() && i < words.len() - 1) {
                return refuse(format!("`{w}` is out of place"));
            }
            trim = Some(w.clone());
        } else {
            edge.push(w);
        }
    }
    let edge = match edge.as_slice() {
        [] => "auto".to_string(),
        ["auto"] => "auto".to_string(),
        ["text"] => "text".to_string(),
        [over @ ("text" | "cap" | "ex"), under @ ("text" | "alphabetic")] => {
            if *under == "alphabetic" {
                format!("{over}-alphabetic")
            } else {
                over.to_string()
            }
        }
        [one @ ("cap" | "ex")] => {
            return refuse(format!(
                "`{one}` needs its under edge (`{one} text` or `{one} alphabetic`)"
            ))
        }
        other => {
            return refuse(format!(
                "`{}` is not a text-box value here",
                other.join(" ")
            ))
        }
    };
    Ok([
        trim.unwrap_or_else(|| {
            if name == "text-box" {
                "trim-both".into()
            } else {
                "none".into()
            }
        }),
        edge,
    ])
}

mod decoration;
mod outline;

fn decoration(text: &str, span: Span, authored_ok: bool) -> Result<[String; 4], LowerError> {
    decoration::parse(text, span, authored_ok)
}

impl Lowerer<'_> {
    pub(super) fn bind_shorthand(
        &mut self,
        a: &Attr,
        scope: &Scope,
        locals: u16,
        font: &[FontUse],
        bindings: &mut Vec<BindingsRow>,
        whole: bool,
    ) -> Result<(), LowerError> {
        if let (true, Expr::Str(text, span)) = (a.name == "font", &a.value) {
            if let Some(keyword) = font_clear(text) {
                let clear = Attr {
                    value: Expr::Str(keyword.into(), *span),
                    ..a.clone()
                };
                let (code, ty) = self.typed_code(&clear.value, scope, locals)?;
                values::check_style_value(
                    &clear,
                    FONT_LONGHANDS,
                    &ty,
                    font,
                    scope,
                    &self.types.shapes,
                )?;
                for row in FONT_LONGHANDS {
                    bindings.push(crate::style_row(*row, code, a.written));
                }
                return Ok(());
            }
        }
        // Type tokens write only their longhands (stage 6 C).
        if a.name == "font" && self.type_font(a, scope, locals, font, bindings)? {
            return Ok(());
        }
        let authored_map = crate::theme::authored_literals_in(&a.value);
        let authored_ok = whole && a.written && !a.name.starts_with("::");
        let mut pending_rows = Vec::new();
        let mut attr_errors = Vec::new();
        for (index, row) in rows(&a.name).iter().copied().enumerate() {
            let value = match component_checked(&a.value, &a.name, index, &|s, raw| {
                authored_ok && self.is_authored_literal(s, raw)
            }) {
                Ok(v) => v,
                Err(first) => {
                    if matches!(
                        a.value,
                        Expr::Ternary(..) | Expr::Match { .. } | Expr::Let { .. } | Expr::Typed(..)
                    ) {
                        for leaf in crate::theme::style_value_leaves(&a.value) {
                            if let Err(e) = component_checked(leaf, &a.name, index, &|s, raw| {
                                authored_ok && self.is_authored_literal(s, raw)
                            }) {
                                attr_errors.push(e);
                            }
                        }
                        if !attr_errors.is_empty() {
                            self.errors.extend(attr_errors);
                            return Ok(());
                        }
                    }
                    return Err(first);
                }
            };
            let component = Attr { value, ..a.clone() };
            let (code, ty) = self.typed_code(&component.value, scope, locals)?;
            values::check_style_all(
                &component,
                &[row],
                &ty,
                font,
                scope,
                &self.types.shapes,
                Some(&authored_map),
                &|s, raw| authored_ok && self.is_authored_literal(s, raw),
                &mut attr_errors,
            );
            pending_rows.push(crate::style_row(row, code, a.written));
        }
        if !attr_errors.is_empty() {
            self.errors
                .extend(crate::theme::reconcile_split_errors(a, attr_errors));
            return Ok(());
        }
        bindings.extend(pending_rows);
        if a.name == "font" {
            let marked = self.b.constant(&Value::Bool(true));
            bindings.push(crate::prop_row(
                exact_kernel::PropId::FontShorthand,
                marked,
                crate::IMPLIED,
            ));
        }
        Ok(())
    }
}

/// Native interaction limits must also cover computed expressions, not only literals.
pub(crate) fn portable_literal(value: &Expr, name: &str) -> Result<(), LowerError> {
    for leaf in contract_checking::value_leaves(value) {
        if !matches!(leaf, Expr::Str(..)) {
            return err("lower-css-interaction", format!("`{name}` takes a CSS keyword literal or a choice of literals so native support can be checked; computed strings cannot be checked"), leaf.span());
        }
    }
    Ok(())
}

/// CSS `text-box-trim` on a block cuts its first and last formatted lines,
/// which the native hosts measure on the `text` itself: the trim (and the
/// `text-box` shorthand) is a `text`'s, and its edge, inherited, may sit
/// anywhere.
pub(crate) fn text_box_trim_refusal(name: &str, tag: &str, module: bool) -> Option<String> {
    (matches!(name, "text-box-trim" | "text-box") && !crate::prose::text_container(tag) && !module).then(|| {
        format!("`{name}` trims a `text`, not `{tag}`; write it on the `text` inside (`text-box-edge` may stay here: it is inherited)")
    })
}

/// A trim Exact cannot draw yet, refused rather than drawn wrong (Inline
/// Layout 3 §4.2): on an inline run, whose own box is cut to its edges
/// rather than its paragraph's first and last lines; and on a paragraph
/// that is itself a multi-column container, where CSS trims every column's
/// first and last lines. A paragraph merely split across an ancestor's
/// columns is trimmed at its outer ends, as `box-decoration-break: slice`
/// has it, and stays admitted.
pub(crate) fn check_text_box(
    tag: &str,
    parent_tag: Option<&str>,
    attrs: &[Attr],
) -> Result<(), LowerError> {
    // The effective trim, columns and display, as the declarations in order leave them: a literal, or each
    // literal a choice may take, is read for what it projects; any other bound value may trim, make columns or
    // lay the text out as flex or grid. Any column count or width other than `auto` makes a multi-column
    // container, a count of one included (its overflow makes more columns).
    let (mut trim, mut count, mut width, mut display) = (None, None, None, None);
    for a in attrs {
        let values = literals(&a.value);
        // `unset` clears a row to its initial value, as a choice that declares nothing does
        let may = |does: &dyn Fn(&str, Span) -> bool| {
            values.as_ref().is_none_or(|v| {
                v.iter()
                    .any(|&(s, span)| !s.trim().eq_ignore_ascii_case("unset") && does(s, span))
            })
        };
        let number = |w: &str| w.parse::<f64>().is_ok();
        let words = |s: &str, count: bool| {
            s.split_whitespace()
                .any(|w| w != "auto" && number(w) == count)
        };
        match a.name.as_str() {
            "text-box" => {
                trim =
                    may(&|s, span| text_box("text-box", s, span).map_or(true, |[t, _]| t != "none"))
                        .then_some(a)
            }
            "text-box-trim" => trim = may(&|s, _| s.trim() != "none").then_some(a),
            "columns" => {
                count = may(&|s, _| words(s, true)).then_some(a);
                width = may(&|s, _| words(s, false)).then_some(a);
            }
            "column-count" => count = may(&|s, _| s.trim() != "auto").then_some(a),
            "column-width" => width = may(&|s, _| s.trim() != "auto").then_some(a),
            "display" => {
                display =
                    may(&|s, _| matches!(s.trim(), "flex" | "grid" | "inline-flex" | "inline-grid"))
                        .then_some(a)
            }
            _ => {}
        }
    }
    let Some(trim) = trim.filter(|_| crate::prose::text_container(tag)) else {
        return Ok(());
    };
    if parent_tag.is_some_and(crate::prose::text_container) {
        return err(
            "lower-attr-tag",
            format!("`{}` on an inline `text` run: Exact trims a paragraph, not a run's own box; set it on the paragraph", trim.name),
            trim.span,
        );
    }
    if let Some(c) = count.or(width) {
        return err(
            "lower-attr-tag",
            format!(
                "`{}` with `{}`: CSS trims the first and last lines of every column, which Exact does not draw yet; put the columns on a `view` around the `text`",
                trim.name, c.name
            ),
            trim.span,
        );
    }
    if let Some(d) = display {
        return err(
            "lower-attr-tag",
            format!(
                "`{}` with `{}`: CSS does not trim a flex or grid container's text, which Exact's native hosts would trim; put the flex or grid on a `view` around the `text`",
                trim.name, d.name
            ),
            trim.span,
        );
    }
    Ok(())
}

/// Each literal a value may take, through `?:` choices, with its span; none
/// when a choice is not a literal. A choice that declares nothing (a
/// conditional class's absent row) takes the row's initial value, which
/// trims nothing, makes no columns and lays nothing out as flex or grid.
fn literals(e: &Expr) -> Option<Vec<(&str, Span)>> {
    match e {
        Expr::Str(s, span) => Some(vec![(s.as_str(), *span)]),
        Expr::None(_) => Some(Vec::new()),
        Expr::Ternary(_, yes, no, _) => Some([literals(yes)?, literals(no)?].concat()),
        // A literal an inline `enum<…>` prop was given is read as written.
        Expr::Let { body, .. } | Expr::Typed(body, ..) => literals(body),
        _ => None,
    }
}

/// CSS's two-value shorthands, each value its own row in this order, one
/// value both rows': `gap` (row, column; CSS Box Alignment 3 §8.3),
/// `overflow` (x, y; CSS Overflow 3 §3.1), `overscroll-behavior` (x, y;
/// CSS Overscroll Behavior 1 §2), and `padding-inline`, `margin-inline` and
/// `inset-inline` (start, end; CSS Logical Properties 1 §4.2, §4.3), whose
/// rows hold the inline start and end (`logical_sides`).
pub(crate) const PAIRS: [[StyleId; 2]; 6] = [
    [StyleId::RowGap, StyleId::ColumnGap],
    [StyleId::OverflowX, StyleId::OverflowY],
    [StyleId::OverscrollBehaviorX, StyleId::OverscrollBehaviorY],
    [StyleId::PaddingLeft, StyleId::PaddingRight],
    [StyleId::MarginLeft, StyleId::MarginRight],
    [StyleId::Left, StyleId::Right],
];
/// The longhands a shorthand's values go to, as an author writes them.
pub(crate) fn longhands(name: &str) -> Vec<String> {
    let sides = ["top", "right", "bottom", "left"];
    match name {
        "border-radius" => ["top-left", "top-right", "bottom-right", "bottom-left"]
            .map(|c| format!("border-{c}-radius"))
            .to_vec(),
        "inset" => sides.map(String::from).to_vec(),
        "gap" => vec!["row-gap".into(), "column-gap".into()],
        "overflow" | "overscroll-behavior" => vec![format!("{name}-x"), format!("{name}-y")],
        "padding-inline" | "margin-inline" | "inset-inline" => {
            vec![format!("{name}-start"), format!("{name}-end")]
        }
        n => match n.strip_prefix("border-") {
            Some(part) => sides.map(|s| format!("border-{s}-{part}")).to_vec(),
            None => sides.map(|s| format!("{n}-{s}")).to_vec(),
        },
    }
}

/// Project an authored style into the same rows and expressions lowering binds.
/// Compiler profiles use this to check shorthand values without a second CSS parser.
pub fn style_values(name: &str, value: &Expr) -> Result<Vec<(StyleId, Expr)>, LowerError> {
    match tags::attr_valued(name, value) {
        Some(tags::AttrTarget::Styles(rows)) => {
            let split = if crate::values::four_sided(rows) {
                sides(name, value)?
            } else {
                None
            };
            Ok(rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    (
                        *row,
                        split
                            .as_ref()
                            .map_or_else(|| value.clone(), |v| v[i].clone()),
                    )
                })
                .collect())
        }
        Some(tags::AttrTarget::Shorthand) => super::shorthands::rows(name)
            .iter()
            .enumerate()
            .map(|(i, row)| Ok((*row, super::shorthands::component(value, name, i)?)))
            .collect(),
        Some(tags::AttrTarget::Flex) => {
            [StyleId::FlexGrow, StyleId::FlexShrink, StyleId::FlexBasis]
                .into_iter()
                .enumerate()
                .map(|(i, row)| Ok((row, crate::values::flex_component(value, i)?)))
                .collect()
        }
        _ => Ok(Vec::new()),
    }
}

/// A computed value that builds a list for a box shorthand (a
/// concatenation, or a `fn` returning one): no host splits a list at run
/// time, since an overriding longhand, an `env()` and the rows' own
/// grammars would each split it differently (LLP 1001 §1). Refused, naming
/// the longhands. A literal (or a literal arm) and a template
/// (`` `${pad}px 0` ``) are split in [`sides`]; a computed single value
/// (`padding=pad`) is every side's, and a computed list that reaches a row
/// is refused there.
pub(crate) fn computed_list(
    l: &Lowerer<'_>,
    scope: &Scope,
    name: &str,
    value: &Expr,
) -> Result<(), LowerError> {
    #[derive(Clone, Copy)]
    struct Sources<'s, 'e> {
        fns: &'s BTreeMap<&'e str, (&'e FnDecl, &'e Expr)>,
        derives: &'e [contract_syntax::Binding],
        component: &'s Scope,
        scope: Option<&'s Scope>,
    }
    /// The `let`s in scope: each name and its value.
    type Env<'e> = Vec<(&'e str, &'e Expr)>;
    /// The texts a computed value can spell, one per way its `?:`, `match`
    /// and the `fn`s it calls can go, a computed part as one word; `None`
    /// when they are too many or the calls too deep to tell.
    fn texts<'e>(
        e: &'e Expr,
        body: Sources<'_, 'e>,
        env: &mut Env<'e>,
        depth: u8,
    ) -> Option<Vec<String>> {
        const MOST: usize = 64;
        // Every text of `a` followed by every text of `b`.
        let join = |a: Vec<String>, b: Vec<String>| -> Option<Vec<String>> {
            (a.len() * b.len() <= MOST).then(|| {
                a.iter()
                    .flat_map(|x| b.iter().map(move |y| format!("{x}{y}")))
                    .collect()
            })
        };
        let either = |mut a: Vec<String>, b: Vec<String>| -> Option<Vec<String>> {
            a.extend(b);
            (a.len() <= MOST).then_some(a)
        };
        Some(match e {
            Expr::Str(s, _) => vec![s.clone()],
            Expr::Template(parts, _) => {
                let mut out = vec![String::new()];
                for p in parts {
                    let part = match p {
                        TemplatePart::Text(t) => vec![t.clone()],
                        TemplatePart::Expr(e) => texts(e, body, env, depth)?,
                    };
                    out = join(out, part)?;
                }
                out
            }
            Expr::Binary(contract_syntax::BinOp::Add, l, r, _) => {
                join(texts(l, body, env, depth)?, texts(r, body, env, depth)?)?
            }
            Expr::Ternary(_, yes, no, _) => {
                either(texts(yes, body, env, depth)?, texts(no, body, env, depth)?)?
            }
            Expr::Match { some, none, .. } => either(
                texts(some, body, env, depth)?,
                texts(none, body, env, depth)?,
            )?,
            Expr::Let {
                name,
                value,
                body: b,
                ..
            } => {
                env.push((name, value));
                let out = texts(b, body, env, depth);
                env.pop();
                out?
            }
            Expr::Ident(name, _) => {
                if let Some(i) = env.iter().rposition(|(n, _)| n == name) {
                    texts(env[i].1, body, &mut env[..i].to_vec(), depth)?
                } else {
                    let mut name = name;
                    let mut scope = body.scope;
                    loop {
                        let Some((contract_types::Ref::Derive(i), ty)) =
                            scope.and_then(|s| s.lookup(name))
                        else {
                            break vec!["x".into()];
                        };
                        if *ty == Ty::Number {
                            break vec!["x".into()];
                        }
                        let value = &body.derives[i as usize].expr;
                        scope = Some(body.component);
                        if let Expr::Ident(alias, _) = value {
                            name = alias;
                            continue;
                        }
                        if depth >= 8 {
                            return None;
                        }
                        break texts(value, Sources { scope, ..body }, &mut Vec::new(), depth + 1)?;
                    }
                }
            }
            Expr::Call(f, _, _) => match body.fns.get(f.as_str()) {
                // A function's parameters and local bindings have their own scope.
                Some((_, b)) if depth < 8 => texts(
                    b,
                    Sources {
                        scope: None,
                        ..body
                    },
                    &mut Vec::new(),
                    depth + 1,
                )?,
                Some(_) => return None,
                None => vec!["x".into()],
            },
            _ => vec!["x".into()],
        })
    }
    // Whether a computed value may hold more than `most` values, or cannot
    // be told not to.
    fn more<'e>(e: &'e Expr, body: Sources<'_, 'e>, env: &mut Env<'e>, most: usize) -> bool {
        texts(e, body, env, 0)
            .is_none_or(|all| all.iter().any(|t| box_sides::values(t).len() > most))
    }
    // Where the value builds a list that is not split at compile time: a
    // literal arm and a template's own white space are ([`sides`]); a
    // `fn`'s result, a `let`'s value and a concatenation are not.
    fn lists<'e>(e: &'e Expr, body: Sources<'_, 'e>, env: &mut Env<'e>) -> Option<Span> {
        match e {
            Expr::Str(..) => None,
            // Refused only where an interpolation adds a value: its white
            // space outside the template's parentheses.
            Expr::Template(parts, at) => {
                let words = template_words(parts, *at).map_or(1, |w| w.len());
                more(e, body, env, words).then(|| e.span())
            }
            Expr::Ternary(_, yes, no, _) => lists(yes, body, env).or_else(|| lists(no, body, env)),
            Expr::Match { some, none, .. } => {
                lists(some, body, env).or_else(|| lists(none, body, env))
            }
            Expr::Let {
                name,
                value,
                body: b,
                ..
            } => {
                env.push((name, value));
                let out = lists(b, body, env);
                env.pop();
                out
            }
            e => more(e, body, env, 1).then(|| e.span()),
        }
    }
    let body = Sources {
        fns: &l.fns,
        derives: &l.root.derives,
        component: &l.sharing.root_scope,
        scope: Some(scope),
    };
    let Some(span) = lists(value, body, &mut Vec::new()) else {
        return Ok(());
    };
    // Exact's box shorthands have no longhand attributes: only a literal value splits
    let message = match name.starts_with("-exact-") {
        true => format!("`{name}` is computed here as a list of values, which no host splits at run time; write a literal `{name}`, or one computed value for every side"),
        false => {
            let longhands: Vec<String> = longhands(name).iter().map(|l| format!("`{l}`")).collect();
            format!(
                "`{name}` is computed here as a list of values, which no host splits at run time; write {} (each may be computed), or a literal `{name}`",
                longhands.join("/")
            )
        }
    };
    err("lower-css-shorthand", message, span)
}

/// A box shorthand (`padding: <length>{1,4}`, `border-color: <color>{1,4}`,
/// …) as four longhand expressions (top, right, bottom, left), or a pair
/// (`gap`, `overflow`, `overscroll-behavior`) as two: every literal the
/// value can produce — a string, or an arm of a conditional — is split into
/// its rows, as is a template ([`template_words`]), and another computed
/// leaf is one value for all of them. `None` when no literal or template
/// names more than one value, so the shorthand stays one binding for its rows.
pub(crate) fn sides(name: &str, value: &Expr) -> Result<Option<Vec<Expr>>, LowerError> {
    let rows = longhands(name).len();
    fn widest(name: &str, rows: usize, e: &Expr) -> Result<usize, LowerError> {
        Ok(match e {
            Expr::Str(s, span) => {
                let n = box_sides::values(s).len();
                if name == "border-radius" && box_sides::elliptical(s) {
                    return err(
                        "lower-attr-value",
                        format!("`border-radius` takes one to four corners, each one length (top-left, top-right, bottom-right, bottom-left); \"{s}\" is an elliptical radius (`/`), which no host draws"),
                        *span,
                    );
                }
                if n > rows {
                    let (count, order) = match name {
                        "border-radius" => ("one to four", "top-left, top-right, bottom-right, bottom-left; no `/` elliptical radii"),
                        "gap" => ("one or two", "row, column"),
                        "-exact-directional-layout-margins" => ("one to four", "top, leading, bottom, trailing"),
                        "padding-inline" | "margin-inline" | "inset-inline" => {
                            ("one or two", "start, end")
                        }
                        _ if rows == 2 => ("one or two", "x, y"),
                        _ => ("one to four", "top, right, bottom, left"),
                    };
                    return err(
                        "lower-attr-value",
                        format!("`{name}` takes {count} values ({order}); \"{s}\" has {n}"),
                        *span,
                    );
                }
                n
            }
            // Checked as the text it spells, each interpolation one value.
            Expr::Template(parts, span) => match template_words(parts, *span) {
                Some(w) if w.len() > 1 => {
                    let text = parts.iter().map(|p| match p {
                        TemplatePart::Text(t) => t.as_str(),
                        TemplatePart::Expr(_) => "${…}",
                    });
                    widest(name, rows, &Expr::Str(text.collect(), *span))?
                }
                _ => 1,
            },
            Expr::Ternary(_, yes, no, _) => widest(name, rows, yes)?.max(widest(name, rows, no)?),
            Expr::Match { some, none, .. } => {
                widest(name, rows, some)?.max(widest(name, rows, none)?)
            }
            // A prop's argument may come typed (`inline::use_node`).
            Expr::Let { body, .. } | Expr::Typed(body, ..) => widest(name, rows, body)?,
            _ => 1,
        })
    }
    fn side(e: &Expr, i: usize) -> Expr {
        match e {
            Expr::Str(s, span) => {
                let v = box_sides::values(s);
                if v.is_empty() {
                    return e.clone();
                }
                let pick = box_sides::pick(v.len(), i);
                // A length in pixels is the number it would be on its own
                // (`border-width` takes only numbers).
                let piece = v[pick];
                match css_number(piece.strip_suffix("px").unwrap_or(piece)) {
                    Some(n) => Expr::Number(n, *span),
                    _ => Expr::Str(piece.to_string(), *span),
                }
            }
            Expr::Template(parts, span) => match template_words(parts, *span) {
                Some(w) if w.len() > 1 => match &w[box_sides::pick(w.len(), i)] {
                    literal @ Expr::Str(..) => side(literal, 0),
                    word => word.clone(),
                },
                _ => e.clone(),
            },
            Expr::Ternary(c, yes, no, span) => Expr::Ternary(
                c.clone(),
                Box::new(side(yes, i)),
                Box::new(side(no, i)),
                *span,
            ),
            Expr::Match {
                subject,
                var,
                some,
                none,
                span,
            } => Expr::Match {
                subject: subject.clone(),
                var: var.clone(),
                some: Box::new(side(some, i)),
                none: Box::new(side(none, i)),
                span: *span,
            },
            Expr::Let {
                name,
                value,
                body,
                span,
            } => Expr::Let {
                name: name.clone(),
                value: value.clone(),
                body: Box::new(side(body, i)),
                span: *span,
            },
            // A side is a value of its own, which the whole's type no longer
            // describes (`"8px 16px"` is a string, its `8` a number).
            Expr::Typed(inner, ..) => side(inner, i),
            other => other.clone(),
        }
    }
    if widest(name, rows, value)? < 2 {
        return Ok(None);
    }
    Ok(Some((0..rows).map(|i| side(value, i)).collect()))
}

/// A template's values, split as a literal's are, at CSS white space outside
/// parentheses in its text: each the template of its pieces, or the literal
/// it is with no interpolation. `None`, so the template is not split, unless
/// each interpolation is plainly part of one value: outside parentheses, a
/// literal one a single token (non-empty, no white space or parentheses),
/// and in a value that also holds text or only such literals. A computed
/// interpolation holding white space reaches its row as a list, which the
/// row refuses as it does `padding=pad` holding one.
fn template_words(parts: &[TemplatePart], span: Span) -> Option<Vec<Expr>> {
    const MARK: char = '\u{e000}';
    let (mut text, mut exprs, mut depth) = (String::new(), Vec::new(), 0usize);
    for p in parts {
        match p {
            TemplatePart::Text(t) if t.contains(MARK) => return None,
            TemplatePart::Text(t) => {
                for c in t.chars() {
                    match c {
                        '(' => depth += 1,
                        ')' => depth = depth.checked_sub(1)?,
                        _ => {}
                    }
                }
                text.push_str(t);
            }
            TemplatePart::Expr(e) => {
                let token = |s: &str| {
                    !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '(' || c == ')')
                };
                if depth > 0 || matches!(e, Expr::Str(s, _) if !token(s)) {
                    return None;
                }
                text.push(MARK);
                exprs.push(e);
            }
        }
    }
    let mut exprs = exprs.into_iter();
    let mut out = Vec::new();
    for word in box_sides::values(&text) {
        let mut pieces = Vec::new();
        for (i, chunk) in word.split(MARK).enumerate() {
            if i > 0 {
                pieces.push(TemplatePart::Expr(exprs.next()?.clone()));
            }
            if !chunk.is_empty() {
                pieces.push(TemplatePart::Text(chunk.into()));
            }
        }
        // A value of computed interpolations alone may be empty.
        let known = |p: &TemplatePart| match p {
            TemplatePart::Text(_) => true,
            TemplatePart::Expr(e) => matches!(e, Expr::Str(..) | Expr::Number(..)),
        };
        let has_text = pieces.iter().any(|p| matches!(p, TemplatePart::Text(_)));
        if !has_text && !pieces.iter().all(known) {
            return None;
        }
        out.push(match pieces.as_slice() {
            [TemplatePart::Text(t)] => Expr::Str(t.clone(), span),
            _ => Expr::Template(pieces, span),
        });
    }
    Some(out)
}
