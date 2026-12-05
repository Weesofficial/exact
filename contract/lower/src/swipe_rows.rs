//! @ref LLP 1116.020 D1 — `delete=action` on a row of a `list` (a grouped
//! list's section row, or a row of a list whose rows are cells) is the
//! row's swipe to delete, written once. The compiler expands it to the
//! swipe form `docs/recipes/list-rows.md` once taught by hand: a sideways
//! snap `scroll` naming the row as its `swipeContent` and a generated
//! destructive button titled "Delete" as its `swipeTrailing`, which a full
//! swipe performs. On iOS that is UIKit's own swipe (the grouped list's
//! cell, or a cell's table: `SwipeActionsIOS.swift`); the web and the Mac
//! scroll it. The gesture runs the action; a confirmation is its handler's.
//!
//! `disabled` beside `delete=` is the delete's: a locked row still opens,
//! and offers no Delete. The button's `testId` is the row's with
//! `-delete` after it.
//!
//! In a grouped list the row is styled as one (`grouped::row`) and the
//! scroll takes only the row's box in its card: its separator. The inset is
//! inside the row, so the cell UIKit swipes and its long-press preview hold
//! it, as a hand-built list's cell does, and the row slides from the card's
//! edge; the Mac's form, whose rows stand in from both edges, keeps its
//! leading inset on the scroll (`grouped-swipe-margin`, and its widest the
//! card less it, `grouped-swipe-max-width`). So the separator
//! the sheet's hosts draw under such a row starts at the scroll's edge (the
//! card's), where UIKit draws its own at the inset.

use crate::metrics::grouped as metric;
use crate::LowerError;
use contract_syntax::{Attr, Expanded, Expr, Node, Span, StyleDecl, TemplatePart, VisitSpans};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// The names the expansion gives the content and the action, where the
/// row has no `id` of its own. Every row repeats them: a swipe row's names
/// resolve inside it, on every host.
const CONTENT: &str = "exact-swipe-row";
const ACTION: &str = "exact-swipe-delete";

/// The sheet rows of a grouped row that are its box in the card, which
/// the scroll takes: its separator.
const BOX: &[&str] = &["grouped-row-separator"];

fn last(attrs: &[Attr], name: &str) -> Option<Attr> {
    attrs.iter().rev().find(|a| a.name == name).cloned()
}

fn untyped(expr: &Expr, keep_enums: bool) -> Expr {
    fn erase(expr: &mut Expr, keep_enums: bool) {
        match expr {
            Expr::Typed(inner, ty, _) => {
                if keep_enums && ty.contains_enum() {
                    erase(inner, keep_enums);
                } else {
                    *expr = untyped(inner, keep_enums);
                }
            }
            _ => {
                for e in expr.operands_mut() {
                    erase(e, keep_enums);
                }
            }
        }
    }
    let mut expr = expr.clone();
    erase(&mut expr, keep_enums);
    expr
}

/// Lowering's evaluator of a constant expression: its text, `None` where it is not constant. The flag asks for a
/// string only.
pub(crate) type Constant<'a> = &'a dyn Fn(&Expr, bool) -> Option<String>;

/// A swipe's name (`swipeContent`, or the `id` it names) as the kernel compares them at run time: the attribute's
/// value folded as lowering folds it, by `constant`, otherwise as written, its types and spans aside. The row
/// disclosure walk reads it; `written` styles a hand-written swipe only where both names are written alike.
pub(crate) fn swipe_name(a: &Attr, constant: Constant<'_>) -> Expr {
    let mut folded = Cow::Borrowed(std::slice::from_ref(a));
    crate::values::fold_attr_templates(&mut folded, &constant);
    let mut e = untyped(&folded[0].value, false);
    e.visit_spans(&mut |s| *s = Span::default());
    e
}

fn implied(name: &str, value: Expr, span: Span) -> Attr {
    Attr {
        name: name.into(),
        value,
        span,
        written: crate::IMPLIED,
    }
}

fn s(name: &str, value: &str, span: Span) -> Attr {
    implied(name, Expr::Str(value.into(), span), span)
}

fn n(name: &str, value: f64, span: Span) -> Attr {
    implied(name, Expr::Number(value, span), span)
}

/// `testId` with `-delete` after it.
fn suffixed(id: &Expr) -> Expr {
    let tail = TemplatePart::Text("-delete".into());
    match id {
        Expr::Str(v, span) => Expr::Str(format!("{v}-delete"), *span),
        Expr::Template(parts, span) => {
            let mut parts = parts.clone();
            parts.push(tail);
            Expr::Template(parts, *span)
        }
        other => Expr::Template(vec![TemplatePart::Expr(other.clone()), tail], other.span()),
    }
}

/// A row that says `delete=`, read: the row without it, the name the
/// scroll's `swipeContent` gives it, and its Delete button.
struct Parts {
    content: Node,
    name: Expr,
    action: Node,
}

/// `node`'s parts when it says `delete=`. `sheet` makes a structural row
/// of the content's a sheet row, under the author's (`grouped::split`), or
/// leaves it as it is.
fn parts(node: &Node, sheet: &dyn Fn(Attr) -> Attr) -> Option<Parts> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
        place,
        panel,
    } = node
    else {
        return None;
    };
    let delete = last(attrs, "delete")?;
    let at = delete.span;
    let disabled = last(attrs, "disabled");
    let mut own: Vec<Attr> = attrs
        .iter()
        .filter(|a| a.name != "delete" && a.name != "disabled")
        .cloned()
        .collect();
    let name = match last(attrs, "id") {
        Some(id) => id.value,
        None => {
            own.push(s("id", CONTENT, *span));
            Expr::Str(CONTENT.into(), *span)
        }
    };
    let mut rows: Vec<Attr> = [
        s("width", "100%", *span),
        n("flex-shrink", 0.0, *span),
        s("scroll-snap-align", "start", *span),
        s("box-sizing", "border-box", *span),
    ]
    .into_iter()
    .map(sheet)
    .collect();
    rows.extend(own);
    let content = Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: rows,
        children: children.clone(),
        span: *span,
        instance: *instance,
        place: *place,
        panel: *panel,
    };
    let mut button = vec![
        s("id", ACTION, at),
        implied("destructive", Expr::Bool(true, at), at),
        implied("press", delete.value.clone(), at),
        s("aria-label", "Delete", at),
        n("flex-shrink", 0.0, at),
        s("scroll-snap-align", "start", at),
        s("display", "flex", at),
        s("align-items", "center", at),
        n("padding-left", 20.0, at),
        n("padding-right", 20.0, at),
        s("background-color", "-exact-system-red", at),
        s("color", "white", at),
    ];
    button.extend(disabled.map(|d| Attr { span: at, ..d }));
    if let Some(id) = last(attrs, "testId") {
        button.push(implied("testId", suffixed(&id.value), at));
    }
    let action = Node::Element {
        tag: "button".into(),
        positional: Vec::new(),
        attrs: button,
        children: vec![Node::Element {
            tag: "text".into(),
            positional: vec![Expr::Str("Delete".into(), at)],
            attrs: Vec::new(),
            children: Vec::new(),
            span: at,
            instance: *instance,
            place: None,
            panel: None,
        }],
        span: at,
        instance: *instance,
        place: None,
        panel: None,
    };
    Some(Parts {
        content,
        name,
        action,
    })
}

/// The scroll holding `content` and `action`, with `rows` under its own.
fn scroll(parts: Parts, rows: Vec<Attr>, span: Span, instance: u32) -> Node {
    let mut attrs = rows;
    attrs.extend([
        s("display", "flex", span),
        s("flex-direction", "row", span),
        implied("swipeContent", parts.name, span),
        s("swipeTrailing", ACTION, span),
        s("overflow-x", "scroll", span),
        s("overflow-y", "hidden", span),
        s("scrollbar-width", "none", span),
        s("scroll-snap-type", "x mandatory", span),
    ]);
    Node::Element {
        tag: "scroll".into(),
        positional: Vec::new(),
        attrs,
        children: vec![parts.content, parts.action],
        span,
        instance,
        place: None,
        panel: None,
    }
}

/// A grouped list's row: `row` styles it, and a row that says `delete=` is
/// styled so and put in its swipe. A swipe written by hand (a `scroll`
/// naming its row as `swipeContent`) is styled the same way: its row is
/// the grouped row and the scroll takes the row's box in the card.
/// `row` styles a row; its flag says the row is a swipe's content.
pub(crate) fn grouped(node: &Node, row: &dyn Fn(&Node, bool) -> Node) -> Node {
    if let Some(styled) = written(node, row) {
        return styled;
    }
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    let sheet = |a: Attr| Attr {
        name: mark(&a.name),
        ..a
    };
    let Some(parts) = parts(node, &sheet) else {
        return row(node, false);
    };
    let (span, instance) = match node {
        Node::Element { span, instance, .. } => (*span, *instance),
        _ => unreachable!("parts reads an element"),
    };
    let (content, outer) = swiped(&parts.content, row, span);
    scroll(Parts { content, ..parts }, outer, span, instance)
}

/// A hand-written swipe in a grouped list: the `scroll` whose
/// `swipeContent` names one of its children. That child is styled as the
/// row and the scroll takes the row's box in the card, the sheet's rows
/// under the author's; `None` for any other node.
fn written(node: &Node, row: &dyn Fn(&Node, bool) -> Node) -> Option<Node> {
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span,
        instance,
        place,
        panel,
    } = node
    else {
        return None;
    };
    // The child whose `id` is written as `swipeContent` is (a template
    // such as `row-${n.id}` included): the same expression, where it is.
    let bare = |e: &Expr| {
        let mut e = untyped(e, false);
        e.visit_spans(&mut |s| *s = Span::default());
        e
    };
    let name = bare(&last(attrs, "swipeContent")?.value);
    let named = |c: &Node| matches!(c, Node::Element { attrs, .. } if last(attrs, "id").is_some_and(|a| bare(&a.value) == name));
    // One content, and no leading inset of the author's on the scroll (the
    // form that puts the row's insets there keeps them there); a class's
    // rows are not read here, so a scroll with one keeps them too.
    let padded = [
        "padding",
        "padding-left",
        "padding-inline",
        "padding-inline-start",
        "class",
    ]
    .iter()
    .any(|p| last(attrs, p).is_some());
    // The content may stand in a wrapper (a row holding leading actions and
    // the content, as Messages' inbox writes it), or in an `if` or `match`
    // arm, one at a time: it is found through elements and arms. In a `for`
    // it would be several elements of one `id`, so none is the row.
    fn count(nodes: &[Node], named: &dyn Fn(&Node) -> bool) -> usize {
        nodes
            .iter()
            .map(|n| match n {
                _ if named(n) => 1,
                Node::Element { children, .. } => count(children, named),
                Node::When {
                    then, otherwise, ..
                } => count(then, named).max(count(otherwise, named)),
                Node::Match { some, none, .. } => count(&some.1, named).max(count(none, named)),
                Node::Each { body, .. } if count(body, named) > 0 => 2,
                _ => 0,
            })
            .sum()
    }
    if tag != "scroll" || padded || count(children, &named) != 1 {
        return None;
    }
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    // Laid out as a row, so its content and actions stand side by side,
    // and sized as the row it stands for.
    let mut outer = vec![
        s(&mark("display"), "flex", *span),
        s(&mark("flex-direction"), "row", *span),
        s(&mark("box-sizing"), "border-box", *span),
    ];
    fn styled(
        nodes: &[Node],
        named: &dyn Fn(&Node) -> bool,
        row: &dyn Fn(&Node, bool) -> Node,
        span: Span,
        outer: &mut Vec<Attr>,
    ) -> Vec<Node> {
        nodes
            .iter()
            .map(|c| match c {
                _ if named(c) => {
                    let (content, rows) = swiped(c, row, span);
                    // Each arm's content gives the scroll the same rows.
                    for r in rows {
                        if !outer.iter().any(|o| o.name == r.name) {
                            outer.push(r);
                        }
                    }
                    content
                }
                Node::When {
                    tag,
                    cond,
                    then,
                    otherwise,
                    span: at,
                } => Node::When {
                    tag: *tag,
                    cond: cond.clone(),
                    then: styled(then, named, row, span, outer),
                    otherwise: styled(otherwise, named, row, span, outer),
                    span: *at,
                },
                Node::Match {
                    tag,
                    subject,
                    some,
                    none,
                    span: at,
                } => Node::Match {
                    tag: *tag,
                    subject: subject.clone(),
                    some: (some.0.clone(), styled(&some.1, named, row, span, outer)),
                    none: styled(none, named, row, span, outer),
                    span: *at,
                },
                Node::Element {
                    tag,
                    positional,
                    attrs,
                    children,
                    span: at,
                    instance,
                    place,
                    panel,
                } if count(children, named) == 1 => Node::Element {
                    tag: tag.clone(),
                    positional: positional.clone(),
                    attrs: attrs.clone(),
                    children: styled(children, named, row, span, outer),
                    span: *at,
                    instance: *instance,
                    place: *place,
                    panel: *panel,
                },
                other => other.clone(),
            })
            .collect()
    }
    let children = styled(children, &named, row, *span, &mut outer);
    outer.extend(attrs.iter().cloned());
    Some(Node::Element {
        tag: tag.clone(),
        positional: positional.clone(),
        attrs: outer,
        children,
        span: *span,
        instance: *instance,
        place: *place,
        panel: *panel,
    })
}

/// `content` styled as the grouped row it stands for, and the sheet rows
/// its swipe's scroll takes: the row's box in the card, and the swipe's
/// leading margin. The row's own leading inset gives way to the swipe's:
/// on the scroll where the Mac's rows stand in, in the content elsewhere.
fn swiped(content: &Node, row: &dyn Fn(&Node, bool) -> Node, span: Span) -> (Node, Vec<Attr>) {
    let mark = |name: &str| format!("{}{name}", crate::grouped::MARK);
    let Node::Element {
        tag,
        positional,
        attrs,
        children,
        span: at,
        instance: own,
        place,
        panel,
    } = row(content, true)
    else {
        unreachable!("row keeps an element")
    };
    let boxed = |a: &Attr| BOX.iter().any(|b| a.name == mark(b));
    let inset = mark("padding-left");
    let mut outer: Vec<Attr> = attrs.iter().filter(|a| boxed(a)).cloned().collect();
    outer.push(s(&mark("margin-left"), &metric("swipe-margin"), span));
    // A scroll written as wide as its card still ends with it.
    outer.push(s(&mark("max-width"), &metric("swipe-max-width"), span));
    let mut inner = vec![s(&inset, &metric("swipe-padding"), span)];
    inner.extend(attrs.into_iter().filter(|a| !boxed(a) && a.name != inset));
    let content = Node::Element {
        tag,
        positional,
        attrs: inner,
        children,
        span: at,
        instance: own,
        place,
        panel,
    };
    (content, outer)
}

/// The rows of a list whose rows are cells (`cells.rs`), each that says
/// `delete=` put in its swipe; `None` when none does.
pub(crate) fn cells(children: &[Node]) -> Option<Vec<Node>> {
    fn says(node: &Node) -> bool {
        match node {
            Node::Element { attrs, .. } => attrs.iter().any(|a| a.name == "delete"),
            Node::Use { .. } | Node::Children { .. } => false,
            node => node.children().any(says),
        }
    }
    fn expand(node: &Node) -> Node {
        match node {
            Node::Element { .. } => cell(node),
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => Node::When {
                tag: *tag,
                cond: cond.clone(),
                then: then.iter().map(expand).collect(),
                otherwise: otherwise.iter().map(expand).collect(),
                span: *span,
            },
            Node::Each {
                tag,
                var,
                index,
                list,
                key,
                body,
                span,
            } => Node::Each {
                tag: *tag,
                var: var.clone(),
                index: index.clone(),
                list: list.clone(),
                key: key.clone(),
                body: body.iter().map(expand).collect(),
                span: *span,
            },
            Node::Match {
                tag,
                subject,
                some,
                none,
                span,
            } => Node::Match {
                tag: *tag,
                subject: subject.clone(),
                some: (some.0.clone(), some.1.iter().map(expand).collect()),
                none: none.iter().map(expand).collect(),
                span: *span,
            },
            other => other.clone(),
        }
    }
    children
        .iter()
        .any(says)
        .then(|| children.iter().map(expand).collect())
}

fn cell(node: &Node) -> Node {
    match node {
        Node::Element { span, instance, .. } => match parts(node, &|a| a) {
            Some(parts) => scroll(parts, Vec::new(), *span, *instance),
            None => node.clone(),
        },
        _ => node.clone(),
    }
}

/// Where an element stands, for `lower-delete-row`: a list's row, a
/// grouped list's section, or anywhere else.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Row,
    Sections,
    Section,
    Other,
}

impl At {
    fn row(self, tag: &str) -> bool {
        self == Self::Row || (self == Self::Section && !matches!(tag, "header" | "footer"))
    }

    fn expand<'a>(
        self,
        node: &'a Node,
        styles: &[StyleDecl],
        c: &crate::keyframes::Context<'_>,
    ) -> Cow<'a, Node> {
        match node {
            Node::Element { tag, .. } if self == Self::Section && self.row(tag) => {
                let class = |attrs: &[Attr]| {
                    crate::class::rows(attrs, &|name| {
                        styles
                            .iter()
                            .find(|s| s.name == name)
                            .map(|s| s.attrs.as_slice())
                    })
                };
                Cow::Owned(grouped(node, &|n, swiped| {
                    crate::grouped::row(n, false, swiped, &class, c)
                }))
            }
            Node::Element { attrs, .. }
                if self == Self::Row && attrs.iter().any(|a| a.name == "delete") =>
            {
                Cow::Owned(cell(node))
            }
            _ => Cow::Borrowed(node),
        }
    }

    fn inside(self, tag: &str, attrs: &[Attr], children: &[Node]) -> Self {
        if tag == "list" {
            match crate::grouped::style(tag, attrs) {
                Ok(Some(_)) => Self::Sections,
                Ok(None) if crate::cells::rows(tag, attrs, children, false) => Self::Row,
                _ => Self::Other,
            }
        } else if tag == "section" && self == Self::Sections {
            Self::Section
        } else {
            Self::Other
        }
    }
}

/// Expand admitted list rows' `delete=` and grouped rows for the semantics
/// embedding, using the plan lowerer's swipe parts, grouped-row precedence,
/// and checked constant evaluator. Classes decide list admission; regions
/// preserve the surrounding row context and lexical scope. A `delete=`
/// outside a list row is dropped as in plan lowering. The rows are read as
/// lowering reads them, a tab panel's out of its arm (`panels`), and the
/// view returned has each panel's arm again.
pub fn expand_row_deletes(expanded: &Expanded, checked: &contract_types::Checked<'_>) -> Vec<Node> {
    fn nodes(
        view: &[Node],
        at: At,
        styles: &[StyleDecl],
        c: &crate::keyframes::Context<'_>,
    ) -> Vec<Node> {
        view.iter().map(|n| node(n, at, styles, c)).collect()
    }
    fn node(n: &Node, at: At, styles: &[StyleDecl], c: &crate::keyframes::Context<'_>) -> Node {
        match n {
            Node::Element { .. } => {
                let expanded = at.expand(n, styles, c);
                let Node::Element {
                    tag,
                    positional,
                    attrs,
                    children,
                    span,
                    instance,
                    place,
                    panel,
                } = expanded.as_ref()
                else {
                    unreachable!("row expansion keeps an element")
                };
                let all = if tag == "list" {
                    drawn(attrs, styles, c)
                } else {
                    Vec::new()
                };
                let inside = at.inside(tag, &all, children);
                let child_ctx = panel.map(|_| c.for_none());
                let child_ctx = child_ctx.as_ref().unwrap_or(c);
                let mut element = Node::Element {
                    tag: tag.clone(),
                    positional: positional.clone(),
                    attrs: attrs.clone(),
                    children: nodes(children, inside, styles, child_ctx),
                    span: *span,
                    instance: *instance,
                    place: *place,
                    panel: *panel,
                };
                if let Node::Element { attrs, .. } = &mut element {
                    if let Some(kept) = stray(attrs) {
                        *attrs = kept;
                    }
                }
                element
            }
            Node::When {
                tag,
                cond,
                then,
                otherwise,
                span,
            } => {
                let inner = c.for_none();
                Node::When {
                    tag: *tag,
                    cond: cond.clone(),
                    then: nodes(then, at, styles, &inner),
                    otherwise: nodes(otherwise, at, styles, &inner),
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
                let inner = c.for_each(var, index.as_deref(), list);
                Node::Each {
                    tag: *tag,
                    var: var.clone(),
                    index: index.clone(),
                    list: list.clone(),
                    key: key.clone(),
                    body: nodes(body, at, styles, &inner),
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
                let some_ctx = c.for_match_some(&some.0, subject);
                let none_ctx = c.for_none();
                Node::Match {
                    tag: *tag,
                    subject: subject.clone(),
                    some: (some.0.clone(), nodes(&some.1, at, styles, &some_ctx)),
                    none: nodes(none, at, styles, &none_ctx),
                    span: *span,
                }
            }
            other => other.clone(),
        }
    }
    let c = crate::keyframes::Context::checked(checked);
    let styles = &checked.file.styles;
    let view = &expanded.root.view;
    if expanded.lazy_panels.is_empty() {
        return nodes(view, At::Other, styles, &c);
    }
    let lifted = crate::panels::lift_view(view.clone(), &expanded.lazy_panels);
    crate::panels::restore_view(nodes(&lifted, At::Other, styles, &c))
}

/// Where the walk stands within a row a `for` repeats.
#[derive(Clone, Copy)]
struct Walk {
    at: At,
    /// A `for` stands between the list or section and here, with only `if`
    /// and `match` between: an element here is a repeated row.
    repeated: bool,
    /// Inside a repeated row that says no `delete=`, outside anything that
    /// holds its own actions (a dialog, a popover, a menu, a swipe's scroll).
    advise: bool,
}

/// Sheet defaults and flag ownership observed while walking expanded list rows.
#[derive(Default)]
pub(crate) struct DragRow {
    pub(crate) box_sizing: bool,
    pub(crate) disabled: Option<Attr>,
}

/// `lower-delete-row`: a `delete=` on an element that is no list row, which
/// lowering drops. Read as the expansion reads rows: a grouped list's
/// section rows, a cell list's children, through `if`, `for` and `match`,
/// each list's attributes after its class's rows, as lowering reads them
/// (`class::rows`, over `styles`).
///
/// @ref LLP 1116.021 D5 — `lower-row-delete-button`: a `button
/// destructive=true` inside the row a `for` repeats, which says no
/// `delete=`. Advice, keyed on structure alone: `destructive` can mean
/// revoke, cancel or reset, so it asks rather than tells. A detail screen's
/// section is no repeated row, and an action in a row's dialog, popover,
/// menu or swipe is that surface's. Round 19's census found it on no row
/// but a per-row delete across the repo's contracts and the docs' blocks.
///
/// `lower-list-section`: a `list` that would be a list of cells but for its
/// `section`s (no `appearance` and not `virtualized`) is neither form,
/// grouped or cells, and draws its rows as written: no separators, and a
/// hand-written swipe that is no row stacks its actions under the content.
/// A windowed list's section rows, sticky headers and all, are the
/// author's (LLP 1083 D5).
pub(crate) fn unplaced(
    checked: &contract_types::Checked<'_>,
    drag_rows: &mut BTreeMap<(Span, u32), DragRow>,
) -> Vec<LowerError> {
    fn walk(
        nodes: &[Node],
        w: Walk,
        styles: &[StyleDecl],
        c: &crate::keyframes::Context<'_>,
        out: &mut Vec<LowerError>,
        drag_rows: &mut BTreeMap<(Span, u32), DragRow>,
    ) {
        for node in nodes {
            match node {
                Node::Element {
                    tag, attrs, span, ..
                } => {
                    let at = w.at;
                    let row = at.row(tag);
                    let delete = attrs.iter().find(|a| a.name == "delete");
                    if let Some(a) = delete.filter(|_| !row) {
                        out.push(LowerError {
                            id: "lower-delete-row",
                            message: "`delete=` is a list row's swipe to delete, and this element is no row of a `list`, so it does nothing here: put it on a row of a grouped list's `section`, or on a row of a `list` whose rows go down the page (docs/recipes/list-rows.md)".into(),
                            span: a.span,
                        });
                    }
                    let literal = |name: &str, value: &str| {
                        attrs
                            .iter()
                            .rev()
                            .find(|a| a.name == name)
                            .is_some_and(|a| matches!(&a.value, Expr::Str(v, _) if v == value))
                    };
                    let holds_actions = tag == "dialog"
                        || attrs
                            .iter()
                            .any(|a| a.name == "popover" || a.name == "swipeTrailing")
                        || literal("role", "menu");
                    let advise = if row {
                        w.repeated && delete.is_none() && !holds_actions
                    } else {
                        w.advise && !holds_actions
                    };
                    // Grouped-row layout precedes admission of any lists it contains.
                    let expanded = at.expand(node, styles, c);
                    let Node::Element {
                        tag,
                        attrs,
                        children,
                        instance,
                        panel,
                        ..
                    } = expanded.as_ref()
                    else {
                        unreachable!("row expansion keeps an element")
                    };
                    // Reuse the expansion's row selection for drag diagnostics,
                    // including named swipe content inside wrappers and arms.
                    let (sheet, own) = crate::grouped::split(attrs);
                    let own = own.as_deref().unwrap_or(attrs);
                    let facts = drag_rows.entry((*span, *instance)).or_default();
                    facts.box_sizing |= (at == At::Section && !row)
                        || sheet
                            .iter()
                            .chain(own.iter().filter(|a| a.written == crate::IMPLIED))
                            .any(|a| a.name == "box-sizing");
                    let all = drawn(attrs, styles, c);
                    facts.disabled = last(&all, "disabled");
                    let list = (tag == "list").then_some(all);
                    if let Some(all) = &list {
                        section_list(all, children, *span, out);
                    }
                    let destructive = attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == "destructive")
                        .is_some_and(|a| matches!(a.value, Expr::Bool(true, _)));
                    if w.advise && !row && tag == "button" && destructive {
                        out.push(LowerError {
                            id: "lower-row-delete-button",
                            message: "if this button deletes the row, write `delete=<its press>` on the row and iOS offers it as a swipe (docs/recipes/list-rows.md)".into(),
                            span: *span,
                        });
                    }
                    let inside = at.inside(tag, list.as_deref().unwrap_or(&[]), children);
                    let w = Walk {
                        at: inside,
                        repeated: false,
                        advise,
                    };
                    let child_ctx = panel.map(|_| c.for_none());
                    walk(
                        children,
                        w,
                        styles,
                        child_ctx.as_ref().unwrap_or(c),
                        out,
                        drag_rows,
                    );
                }
                Node::Each {
                    var,
                    index,
                    list,
                    body,
                    ..
                } => {
                    let repeated = w.repeated || matches!(w.at, At::Row | At::Section);
                    let inner = c.for_each(var, index.as_deref(), list);
                    walk(body, Walk { repeated, ..w }, styles, &inner, out, drag_rows)
                }
                Node::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    let some_ctx = c.for_match_some(&some.0, subject);
                    let none_ctx = c.for_none();
                    walk(&some.1, w, styles, &some_ctx, out, drag_rows);
                    walk(none, w, styles, &none_ctx, out, drag_rows);
                }
                Node::When {
                    then, otherwise, ..
                } => {
                    let inner = c.for_none();
                    walk(then, w, styles, &inner, out, drag_rows);
                    walk(otherwise, w, styles, &inner, out, drag_rows);
                }
                Node::Use { children, .. } => walk(
                    children,
                    Walk {
                        at: At::Other,
                        repeated: false,
                        advise: false,
                    },
                    styles,
                    c,
                    out,
                    drag_rows,
                ),
                Node::Children { .. } => {}
            }
        }
    }
    let c = crate::keyframes::Context::checked(checked);
    let mut out = Vec::new();
    let top = Walk {
        at: At::Other,
        repeated: false,
        advise: false,
    };
    walk(
        &checked.expanded.root.view,
        top,
        &checked.file.styles,
        &c,
        &mut out,
        drag_rows,
    );
    // A component used twice is inlined twice: one warning for its source.
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|e| seen.insert((e.id, e.span)));
    out
}

/// `lower-list-section` for a `list` of the attributes `all` (its class's
/// rows first) and `children`.
fn section_list(all: &[Attr], children: &[Node], span: Span, out: &mut Vec<LowerError>) {
    let windowed =
        last(all, "virtualized").is_some_and(|a| !matches!(a.value, Expr::Bool(false, _)));
    if !windowed
        && crate::grouped::style("list", all).ok().flatten().is_none()
        && crate::cells::sectioned(children)
        && crate::cells::rows("list", all, &[], false)
    {
        out.push(LowerError {
            id: "lower-list-section",
            message: "this `list` holds a `section` but has no `appearance`, so it is neither a grouped list nor a list of cells: its rows are drawn as written, with none of the platform's separators or pressed-row highlight, and a row's `delete=` does nothing. Sections are a grouped list's: write `appearance=\"auto\"` on the list (`listStyle=\"plain\"` for a plain list's look) and put each of its children in a `section`, or drop the `section` so each child of the list is a cell; rows of your own drawing say `appearance=\"none\"` (docs/recipes/list-rows.md)".into(),
            span,
        });
    }
}

/// An element's attributes as lowering reads them: its grouped sheet,
/// class rows, then its own, with constant templates folded in `c`.
/// A class the build refuses adds none.
fn drawn(attrs: &[Attr], styles: &[StyleDecl], c: &crate::keyframes::Context<'_>) -> Vec<Attr> {
    // Only the semantics adds non-enum prop ascriptions; enum ascriptions
    // also survive the plan's expansion and must keep its admission decision.
    let constant = |e: &Expr, string_only| c.template_constant(e, string_only);
    let mut attrs: Vec<Attr> = attrs
        .iter()
        .map(|a| Attr {
            value: untyped(&a.value, true),
            ..a.clone()
        })
        .collect();
    for a in &mut attrs {
        crate::values::fold_attr_template(a, &constant);
    }
    let (sheet, own) = crate::grouped::split(&attrs);
    let attrs = own.as_deref().unwrap_or(&attrs);
    let style = |name: &str| {
        styles
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.attrs.as_slice())
    };
    let mut class = crate::class::rows(attrs, &style).ok().flatten();
    if let Some((_, rows)) = &mut class {
        for a in rows {
            crate::values::fold_attr_template(a, &constant);
        }
    }
    let own = attrs.iter().filter(|a| a.name != "class").cloned();
    sheet
        .into_iter()
        .chain(class.map(|(_, rows)| rows).unwrap_or_default())
        .chain(own)
        .collect()
}

/// An element's attributes without a `delete=` that is no list row's,
/// which `lower-delete-row` names; `None` when it has none.
pub(crate) fn stray(attrs: &[Attr]) -> Option<Vec<Attr>> {
    // `-exact-row-look` speaks only to a grouped list's row (`grouped::row`), which took it out.
    let gone = |a: &Attr| a.name == "delete" || a.name == crate::row_look::ROW_LOOK;
    attrs
        .iter()
        .any(gone)
        .then(|| attrs.iter().filter(|a| !gone(a)).cloned().collect())
}
