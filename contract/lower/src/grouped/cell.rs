//! Whether a row is the platform's standard cell, as the kernel reads one
//! (`GroupedRow`): a leading symbol and a trailing accessory at most around
//! a title, a title and a value, or a `column` of one or two texts.

use super::inputs::{column_row, input_type};
use super::{accessory, hidden, symbol};
use contract_syntax::{Attr, Expr, Node};
use exact_kernel::{Display, FlexDirection, JustifyContent, NodeType, PropId, StyleId};
use std::borrow::Cow;

/// Apply the grouped sheet after choosing the row's authored content.
/// A plain horizontal row can use the same inner box as a handwritten row.
pub(crate) fn row(
    node: &Node,
    separated: bool,
    swiped: bool,
    class: super::ClassRows<'_>,
    constants: &crate::keyframes::Context<'_>,
) -> Node {
    let wrap_justified = || {
        let Node::Element {
            tag,
            positional,
            attrs,
            children,
            span,
            instance,
            place,
            panel: None,
        } = node
        else {
            return None;
        };
        if swiped || tag != "row" || !positional.is_empty() || children.is_empty() {
            return None;
        }
        let mut alignment = None;
        let mut direction = None;
        for attr in attrs {
            match attr.name.as_str() {
                "id" | "testId" | "color" => {}
                "justify-content" if alignment.is_none() => {
                    let value = literal(&attr.value, constants)?;
                    if JustifyContent::from_name(value.trim())? == JustifyContent::Normal {
                        return None;
                    }
                    alignment = Some(attr.clone());
                }
                "flex-direction" if direction.is_none() => {
                    let value = literal(&attr.value, constants)?;
                    if !matches!(value.trim(), "row" | "row-reverse") {
                        return None;
                    }
                    direction = Some(attr.clone());
                }
                _ => return None,
            }
        }
        let alignment = alignment?;
        // Evaluate each constant image source once for accessory checks,
        // label detection and the grouped sheet, while keeping the original
        // image node in the inner row so lowering validates it as written.
        let passive = |node: &Node| -> Option<(Node, Node)> {
            let Node::Element {
                tag,
                children,
                attrs,
                positional,
                ..
            } = node
            else {
                return None;
            };
            let passive_attr = |a: &Attr| {
                matches!(
                    a.name.as_str(),
                    "id" | "testId"
                        | "font"
                        | "font-family"
                        | "font-size"
                        | "font-weight"
                        | "font-style"
                        | "color"
                        | "width"
                        | "height"
                        | "object-fit"
                ) || matches!(
                    crate::tags::attr(&a.name),
                    Some(crate::tags::AttrTarget::Prop(PropId::AccessibilityLabel))
                ) || (tag == "image"
                    && matches!(
                        crate::tags::attr(&a.name),
                        Some(
                            crate::tags::AttrTarget::Prop(PropId::AccessibilityElementsHidden)
                                | crate::tags::AttrTarget::Styles(&[
                                    StyleId::SymbolRendering | StyleId::SymbolPalette
                                ])
                        )
                    ))
            };
            if !children.is_empty() || !attrs.iter().all(passive_attr) {
                return None;
            }
            match (tag.as_str(), positional.as_slice()) {
                ("text", _) => Some((node.clone(), node.clone())),
                ("image", [source]) => {
                    let src = Expr::Str(literal(source, constants)?.into_owned(), source.span());
                    let mut folded = node.clone();
                    let Node::Element { positional, .. } = &mut folded else {
                        unreachable!()
                    };
                    positional[0] = src;
                    Some((node.clone(), folded))
                }
                _ => None,
            }
        };
        let (mut parts, folded): (Vec<_>, Vec<_>) = children
            .iter()
            .map(passive)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .unzip();
        if folded.last().and_then(symbol).and_then(accessory).is_some() {
            return None;
        }
        let text = |node: &Node| matches!(node, Node::Element { tag, .. } if tag == "text");
        let labels = &folded[usize::from(folded.first().and_then(symbol).is_some())..];
        let speaks_for_row = (1..=2).contains(&labels.len()) && labels.iter().all(text);
        let mut seen_title = false;
        for part in &mut parts {
            if let Node::Element {
                tag, attrs, span, ..
            } = part
            {
                if tag == "text" && std::mem::replace(&mut seen_title, true) {
                    attrs.insert(0, super::attr("color", super::value::ink(*span), *span));
                }
            }
        }
        let mut outer_attrs = attrs.clone();
        outer_attrs.retain(|a| !matches!(a.name.as_str(), "justify-content" | "flex-direction"));
        if speaks_for_row {
            outer_attrs.push(super::attr(
                "grouped-plain-label",
                Expr::Bool(true, *span),
                *span,
            ));
        }
        let mut inner_attrs = vec![super::s("width", "100%", *span), alignment];
        inner_attrs.extend(direction);
        let aligned = Node::Element {
            tag: tag.clone(),
            positional: Vec::new(),
            attrs: outer_attrs,
            children: vec![Node::Element {
                tag: "row".into(),
                positional: Vec::new(),
                attrs: inner_attrs,
                children: parts,
                span: *span,
                instance: *instance,
                place: None,
                panel: None,
            }],
            span: *span,
            instance: *instance,
            place: *place,
            panel: None,
        };
        Some(super::styled(
            &aligned,
            Some(&folded),
            separated,
            swiped,
            class,
        ))
    };
    wrap_justified().unwrap_or_else(|| {
        let content = crate::row_look::yielded(node);
        super::styled(
            content.as_ref().unwrap_or(node),
            None,
            separated,
            swiped,
            class,
        )
    })
}

fn literal<'a>(value: &'a Expr, constants: &crate::keyframes::Context<'_>) -> Option<Cow<'a, str>> {
    match value {
        Expr::Str(s, _) => Some(Cow::Borrowed(s)),
        other => constants.template_constant(other, true).map(Cow::Owned),
    }
}

pub(super) trait RegionScope: Sized {
    fn for_when(&self) -> Self;
    fn for_each(&self, var: &str, index: Option<&str>, list: &Expr) -> Self;
    fn for_match(&self, name: &str, subject: &Expr) -> (Self, Self);
}

impl RegionScope for () {
    fn for_when(&self) -> Self {}
    fn for_each(&self, _: &str, _: Option<&str>, _: &Expr) -> Self {}
    fn for_match(&self, _: &str, _: &Expr) -> (Self, Self) {
        ((), ())
    }
}

impl RegionScope for crate::keyframes::Context<'_> {
    fn for_when(&self) -> Self {
        self.for_none()
    }
    fn for_each(&self, var: &str, index: Option<&str>, list: &Expr) -> Self {
        self.for_each(var, index, list)
    }
    fn for_match(&self, name: &str, subject: &Expr) -> (Self, Self) {
        (self.for_match_some(name, subject), self.for_none())
    }
}

/// `node` with `f` applied to each element it is or holds through `if`,
/// `for` and `match`, carrying each region's lexical scope.
pub(super) fn over<C: RegionScope>(
    node: &Node,
    ctx: &C,
    f: &mut dyn FnMut(&Node, &C) -> Result<Node, crate::LowerError>,
) -> Result<Node, crate::LowerError> {
    let all = |nodes: &[Node],
               ctx: &C,
               f: &mut dyn FnMut(&Node, &C) -> Result<Node, crate::LowerError>| {
        nodes
            .iter()
            .map(|n| over(n, ctx, f))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match node {
        Node::Element { .. } => f(node, ctx)?,
        Node::When {
            tag,
            cond,
            then,
            otherwise,
            span,
        } => {
            let inner = ctx.for_when();
            Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: all(then, &inner, f)?,
                otherwise: all(otherwise, &inner, f)?,
                span: *span,
            }
        }
        Node::Each {
            tag,
            var,
            index,
            list,
            key,
            body,
            span,
        } => {
            let inner = ctx.for_each(var, index.as_deref(), list);
            Node::Each {
                tag: *tag,
                var: var.clone(),
                index: index.clone(),
                list: list.clone(),
                key: key.clone(),
                body: all(body, &inner, f)?,
                span: *span,
            }
        }
        Node::Match {
            tag,
            subject,
            some,
            none,
            span,
        } => {
            let (some_ctx, none_ctx) = ctx.for_match(&some.0, subject);
            Node::Match {
                tag: *tag,
                subject: subject.clone(),
                some: (some.0.clone(), all(&some.1, &some_ctx, f)?),
                none: all(none, &none_ctx, f)?,
                span: *span,
            }
        }
        Node::Use { .. } | Node::Children { .. } => node.clone(),
    })
}

/// A row's shown parts between a leading symbol and a trailing accessory.
pub(super) fn texts(mut parts: Vec<&Node>, include_radio: bool) -> Vec<&Node> {
    // What the kernel reads at a row's ends, or a condition between it and
    // nothing (a checkmark shown by an `if`).
    fn either(node: &Node, part: &dyn Fn(&Node) -> bool) -> bool {
        match node {
            Node::When {
                then, otherwise, ..
            } => [then, otherwise]
                .iter()
                .all(|arm| matches!(arm.as_slice(), [] | [_]) && arm.iter().all(part)),
            other => part(other),
        }
    }
    let leading = |n: &Node| symbol(n).is_some_and(|s| include_radio || accessory(s).is_none());
    let radio = |n: &Node| {
        include_radio
            && matches!(n, Node::Element { tag, .. } if tag == "input")
            && input_type(n).as_deref() == Some("radio")
    };
    let trailing = |n: &Node| match n {
        Node::Element { tag, children, .. } => match tag.as_str() {
            "image" => symbol(n).is_some_and(|s| accessory(s).is_some()),
            "input" => radio(n) || input_type(n).as_deref() == Some("checkbox"),
            "button" => {
                matches!(children.as_slice(), [only] if symbol(only).is_some_and(|s| s == "info.circle" || s == "info.circle.fill"))
            }
            _ => false,
        },
        _ => false,
    };
    if parts.last().is_some_and(|last| either(last, &trailing)) {
        parts.pop();
    } else if include_radio && parts.first().is_some_and(|first| either(first, &radio)) {
        parts.remove(0);
    }
    if parts.first().is_some_and(|first| either(first, &leading)) {
        parts.remove(0);
    }
    parts
}

/// Whether `nodes` show one text or two: a cell's title and its value or
/// subtitle.
pub(super) fn standard_text_lines<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> bool {
    text_lines(nodes).is_some_and(|(low, high)| low >= 1 && high <= 2)
}

/// Only a statically visible column of two unconditional texts takes the
/// two-line minimum. Conditional content and layout grow from the one-line
/// minimum without moving child bindings into the row's scope.
pub(super) fn has_subtitle<'a>(
    attrs: &[Attr],
    children: &'a [Node],
    column: bool,
    class: super::ClassRows<'_>,
) -> bool {
    let shown_parts = |nodes: &'a [Node]| {
        let mut parts = Vec::new();
        for node in nodes {
            if let Node::Element { attrs, .. } = node {
                let classed = class(attrs).ok()?.map(|(_, rows)| rows).unwrap_or_default();
                let display = literal_row(attrs, &classed, "display", "block")?;
                if Display::from_name(display)? == Display::None {
                    continue;
                }
            }
            parts.push(node);
        }
        Some(parts)
    };
    let two_texts = |nodes| {
        shown_parts(nodes).is_some_and(|parts| {
            matches!(parts.as_slice(), [Node::Element { tag: title, .. }, Node::Element { tag: subtitle, .. }]
                if title == "text" && subtitle == "text")
        })
    };
    let default = if column { "column" } else { "row" };
    let Some(direction) = column_layout(attrs, class, "flex", default) else {
        return false;
    };
    if matches!(
        direction,
        FlexDirection::Column | FlexDirection::ColumnReverse
    ) {
        return two_texts(children);
    }
    let Some(parts) = shown_parts(children) else {
        return false;
    };
    let parts = texts(parts, true);
    let [Node::Element {
        tag,
        attrs,
        children,
        ..
    }] = parts.as_slice()
    else {
        return false;
    };
    let Some(tag) = crate::tags::tag(tag).filter(|tag| tag.node_type == NodeType::View) else {
        return false;
    };
    let fixed = |id, default| {
        tag.fixed_styles
            .iter()
            .find(|(row, _)| *row == id)
            .map_or(default, |(_, value)| *value)
    };
    column_layout(
        attrs,
        class,
        fixed(StyleId::Display, "block"),
        fixed(StyleId::FlexDirection, "row"),
    ) == Some(FlexDirection::Column)
        && two_texts(children)
}

fn column_layout(
    attrs: &[Attr],
    class: super::ClassRows<'_>,
    display: &str,
    direction: &str,
) -> Option<FlexDirection> {
    let classed = class(attrs).ok()?.map(|(_, rows)| rows).unwrap_or_default();
    if literal_row(attrs, &classed, "display", display)? != "flex" {
        return None;
    }
    FlexDirection::from_name(literal_row(attrs, &classed, "flex-direction", direction)?)
}

fn literal_row<'a>(
    attrs: &'a [Attr],
    classed: &'a [Attr],
    name: &str,
    default: &'a str,
) -> Option<&'a str> {
    let rows = classed.iter().chain(attrs);
    if rows
        .clone()
        .any(|a| contract_syntax::state::state_of(&a.name).is_some_and(|(_, row)| row == name))
    {
        return None;
    }
    match rows.rev().find(|a| a.name == name).map(|a| &a.value) {
        Some(Expr::Str(value, _)) => Some(value.trim()),
        None => Some(default),
        _ => None,
    }
}

/// How many texts `nodes` show, fewest and most, an `if` or a `match`
/// showing one of them included; `None` when anything else is among them.
pub(super) fn text_lines<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> Option<(usize, usize)> {
    nodes
        .into_iter()
        .try_fold((0, 0), |(low, high), c| match c {
            Node::Element { tag, .. } if tag == "text" && hidden(c) => Some((low, high)),
            Node::Element { tag, .. } if tag == "text" => Some((low + 1, high + 1)),
            Node::When { .. } | Node::Match { .. } => {
                let [first, second] = c.child_lists();
                let (a, b) = (text_lines(first)?, text_lines(second)?);
                Some((low + a.0.min(b.0), high + a.1.max(b.1)))
            }
            _ => None,
        })
}

/// Whether a row's part is a column of one shown text.
pub(super) fn one_line(node: &Node) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if !hidden(node) && column_row(tag, attrs) && text_lines(children) == Some((1, 1)))
}

/// Whether a row's part is lines stacked in the row: a shown element that
/// lays out as a column around two parts or more (a column with nothing in
/// it is a box, as a cover's placeholder is). `part` reads an `if` through.
pub(super) fn stacks(node: &Node) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if !hidden(node) && column_row(tag, attrs) && children.iter().filter(|c| !hidden(c)).count() >= 2)
}

/// Omit the sheet only where the box value is known to be present.
/// Opaque expressions keep it: they may evaluate to `none`, which clears
/// the kernel's written bit and restores the standard subtitle cell.
fn without_box(
    attrs: &[contract_syntax::Attr],
    class: super::ClassRows<'_>,
    is_box: impl Fn(exact_kernel::StyleMask) -> bool,
    mut fallback: Expr,
) -> Expr {
    fn absent(value: &Expr, fallback: &Expr) -> Expr {
        match value {
            Expr::None(_) => fallback.clone(),
            Expr::Ternary(cond, yes, no, _) if matches!(cond.as_ref(), Expr::Bool(..)) => absent(
                if matches!(cond.as_ref(), Expr::Bool(true, _)) {
                    yes
                } else {
                    no
                },
                fallback,
            ),
            Expr::Ternary(cond, yes, no, span) => {
                let yes = absent(yes, fallback);
                let no = absent(no, fallback);
                if yes == no {
                    yes
                } else {
                    Expr::Ternary(cond.clone(), Box::new(yes), Box::new(no), *span)
                }
            }
            Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::Some(..) => {
                Expr::None(fallback.span())
            }
            _ => fallback.clone(),
        }
    }
    let classed = class(attrs)
        .ok()
        .flatten()
        .map(|(_, rows)| rows)
        .unwrap_or_default();
    // Resolve longhands before testing presence: an inline shorthand can
    // clear a class's corner, and a longhand can replace part of a shorthand.
    let mut seen = exact_kernel::StyleMask::default();
    for a in classed.iter().chain(attrs).rev() {
        let mut written = exact_kernel::StyleMask::default();
        for id in crate::tags::rows(a) {
            if !seen.has(id) && a.written {
                written.set(id);
            }
            seen.set(id);
        }
        if is_box(written) {
            fallback = absent(&a.value, &fallback);
        }
    }
    fallback
}

/// A row's block padding, the cell's content margins (`row-padding-block`),
/// unless the row, or the subtitle-shaped column it holds (`subtitle`, its
/// attributes), is known to write a box: a literal 300-point tile is the row's
/// border box (`without_box`).
pub(super) fn row_padding(
    row: &[contract_syntax::Attr],
    subtitle: Option<&[contract_syntax::Attr]>,
    class: super::ClassRows<'_>,
    span: contract_syntax::Span,
) -> Expr {
    let padding = without_box(
        row,
        class,
        |w| exact_kernel::grouped::authored_row_box(w, false),
        super::mv("row-padding-block", span),
    );
    match subtitle {
        Some(attrs) => without_box(
            attrs,
            class,
            exact_kernel::grouped::authored_subtitle_box,
            padding,
        ),
        None => padding,
    }
}

/// A subtitle-shaped column keeps its text spacing, and takes the stack's
/// block padding (`lines-padding-block`) unless it or its row is known to
/// write a box.
pub(super) fn column(
    node: &Node,
    row: &[contract_syntax::Attr],
    class: super::ClassRows<'_>,
) -> Node {
    let Node::Element { attrs, span, .. } = node else {
        return node.clone();
    };
    let padding = without_box(
        row,
        class,
        |w| exact_kernel::grouped::authored_row_box(w, false),
        super::mv("lines-padding-block", *span),
    );
    let padding = without_box(
        attrs,
        class,
        exact_kernel::grouped::authored_subtitle_box,
        padding,
    );
    super::lines::subtitle(node, padding)
}
