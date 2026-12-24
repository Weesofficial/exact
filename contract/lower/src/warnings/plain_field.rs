//! `lower-field-invisible`: a text field that UIKit draws as nothing. A default field is
//! the platform's own (LLP 1104), and `UITextField` and `UITextView` have no border,
//! background or label of their own. macOS, Android, Linux, Windows and the web each draw
//! a box for the same source, so only a compile for iOS warns.
//!
//! A field is named only when it certainly starts blank: no placeholder, no text, no box
//! of its own and none around it. Whatever the check cannot read counts as visible.

use super::{computed, has, literal};
use crate::control_roles::Rows;
use crate::LowerError;
use contract_syntax::{Attr, Component, Expr, Node, Span, Stmt, StyleDecl};

/// What an author arranges by hand: a field laid over drawn cells, a transparent one that
/// takes the keyboard, or a view a hatch styles in Swift.
const ARRANGED: &[&str] = &["position", "opacity", "display", "visibility", "hatch"];

/// Where a node stands: at the root, in a `row`, in something that shows a box.
#[derive(Clone, Copy)]
struct Around {
    root: bool,
    row: bool,
    boxed: bool,
}

pub(super) fn check(root: &Component, styles: &[StyleDecl], out: &mut Vec<LowerError>) {
    let around = Around {
        root: true,
        row: false,
        boxed: false,
    };
    walk(&root.view, around, (root, styles), out);
}

fn walk(
    nodes: &[Node],
    around: Around,
    app: (&Component, &[StyleDecl]),
    out: &mut Vec<LowerError>,
) {
    let ruled = |i: usize| nodes.get(i).is_some_and(|node| line(node, app.1));
    for (i, node) in nodes.iter().enumerate() {
        let Node::Element {
            tag,
            attrs,
            children,
            span,
            ..
        } = node
        else {
            for list in node.child_lists() {
                walk(list, around, app, out);
            }
            continue;
        };
        if around.boxed || ruled(i + 1) || i > 0 && ruled(i - 1) {
            continue;
        }
        let rows = Rows::of(attrs, app.1);
        if crate::fields::field(tag, attrs) {
            if blank(attrs, &rows, app.0) {
                out.push(warning(tag, attrs, *span));
            }
            continue;
        }
        let inside = Around {
            root: false,
            row: tag == "row",
            boxed: shows_box(attrs, &rows, around),
        };
        walk(children, inside, app, out);
    }
}

/// A line drawn next to a field, or next to an element that holds one.
fn line(node: &Node, styles: &[StyleDecl]) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if tag == "hr" || children.is_empty() && Rows::of(attrs, styles).all().any(paints))
}

fn blank(attrs: &[Attr], rows: &Rows, root: &Component) -> bool {
    let unlabelled = !has(attrs, "placeholder") || literal(attrs, "placeholder") == Some("");
    // UIKit draws a search field's own rounded box.
    let search = has(attrs, "type") && (computed(attrs, "type") || is(attrs, "type", "search"));
    unlabelled
        && !search
        && !rows
            .all()
            .any(|a| paints(a) || ARRANGED.contains(&&*a.name))
        && starts_empty(attrs, root)
}

fn is(attrs: &[Attr], name: &str, value: &str) -> bool {
    literal(attrs, name).is_some_and(|v| v.eq_ignore_ascii_case(value))
}

/// Whether the field has no text until someone types in it: no `value`, or a state that
/// starts as `""` and that only this field's own handlers fill.
fn starts_empty(attrs: &[Attr], root: &Component) -> bool {
    let state = match attrs.iter().rev().find(|a| a.name == "value") {
        None => return true,
        Some(a) => match &a.value {
            Expr::Str(text, _) => return text.is_empty(),
            Expr::Ident(name, _) => name,
            _ => return false,
        },
    };
    let own = |action: &str| {
        attrs.iter().any(
            |a| matches!(&a.value, Expr::Ident(name, _) | Expr::Call(name, ..) if name == action),
        )
    };
    root.states
        .iter()
        .any(|s| s.name == *state && matches!(&s.expr, Expr::Str(text, _) if text.is_empty()))
        && !root.persists(state)
        && !root
            .actions
            .iter()
            .any(|action| !own(&action.name) && fills(&action.body, state))
}

/// Whether a statement can give `state` a text other than `""`.
fn fills(body: &[Stmt], state: &str) -> bool {
    body.iter().any(|stmt| match stmt {
        Stmt::Assign { target, expr, .. } => {
            target == state && !matches!(expr, Expr::Str(text, _) if text.is_empty())
        }
        Stmt::If {
            then, otherwise, ..
        } => fills(then, state) || fills(otherwise, state),
        Stmt::Match { some, none, .. } => fills(&some.1, state) || fills(none, state),
        Stmt::MatchArms { arms, .. } => arms.iter().any(|arm| fills(&arm.body, state)),
        Stmt::Call { body, .. } => fills(body, state),
        _ => false,
    })
}

/// Whether an attribute can draw a background, border or shadow. A width, colour or
/// radius alone draws none, as in CSS.
fn paints(a: &Attr) -> bool {
    let border = a.name.starts_with("border")
        && !["-width", "-color", "-radius"]
            .iter()
            .any(|end| a.name.ends_with(end));
    if !border
        && !matches!(
            &*a.name,
            "background-color" | "background-image" | "backgroundMaterial" | "box-shadow"
        )
    {
        return false;
    }
    match &a.value {
        Expr::Str(value, _) => !value.split_ascii_whitespace().any(|word| {
            matches!(word, "none" | "hidden" | "transparent")
                || border && matches!(word, "0" | "0px")
        }),
        _ => true,
    }
}

/// Whether an element around a field shows where the field is: a card, a bar, a grouped
/// list, an alert, or a view a hatch styles. A page's background does not.
fn shows_box(attrs: &[Attr], rows: &Rows, around: Around) -> bool {
    let native = has(attrs, "hatch")
        || has(attrs, "listStyle") && !is(attrs, "listStyle", "none")
        || is(attrs, "role", "alertdialog")
        || has(attrs, "toolbarPlacement");
    let mut painted = rows.all().filter(|a| paints(a)).peekable();
    native
        || painted.peek().is_some()
            && !(painted.all(|a| a.name.starts_with("background-"))
                && fills_page(attrs, rows, around))
}

fn fills_page(attrs: &[Attr], rows: &Rows, around: Around) -> bool {
    around.root
        || has(attrs, "navigationKey")
        || rows.all().any(|a| match &*a.name {
            "flex" | "flex-grow" => !around.row,
            "inset" => true,
            "height" | "min-height" => {
                matches!(&a.value, Expr::Str(v, _) if v.starts_with("100"))
            }
            _ => false,
        })
}

fn warning(tag: &str, attrs: &[Attr], span: Span) -> LowerError {
    let name = literal(attrs, "aria-label").filter(|name| !name.is_empty());
    let field = name.map_or(format!("this `{tag}`"), |name| {
        format!("the `{tag}` \"{name}\"")
    });
    LowerError {
        id: "lower-field-invisible",
        message: format!(
            "on iOS, nothing shows where {field} is until it has focus or text: UIKit draws no border, background or label for a plain text field. Add `placeholder=\"{}\"`, or draw its box with a background, border or shadow",
            name.unwrap_or("Name").replace('"', "\\\"")
        ),
        span,
    }
}
