//! `class=` (LLP 1017 P6): a node names a `style`, `none`, or chooses among
//! styles with nested ternaries `class=(c1 ? A : c2 ? B : C)`. Either way its
//! rows come in ahead of the node's own attributes, which win for the same name.

use crate::tags::{self, AttrTarget};
use crate::{err, LowerError, Lowerer};
use contract_syntax::class::{self as syntax_class, ClassError, ClassLeaf};
use contract_syntax::media::{media_attr, media_of};
use contract_syntax::state::state_of;
use contract_syntax::{Attr, Expr, Node, Span};
use std::collections::BTreeSet;

type ClassRowsWithFallbacks = (String, Vec<Attr>, BTreeSet<(String, Span)>);

impl Lowerer<'_> {
    /// A node's class rows as attributes ([`rows`]), from this file's styles.
    pub(crate) fn class_rows(
        &self,
        attrs: &[Attr],
    ) -> Result<Option<(String, Vec<Attr>)>, LowerError> {
        rows(attrs, &|name| self.styles.get(name).map(Vec::as_slice))
    }
}

/// A node's class rows as attributes, with a label for the source map: a
/// named style's rows as declared; a choice's as one `cond ? A's : B's` per
/// attribute either style sets. A side that does not set a row is `none`,
/// letting any earlier implied row (a tag's fixed style, a link's colour, a
/// grouped sheet) stand unwritten or clearing to the kernel's default.
/// Attributes that write one row under different names (a shorthand and its
/// longhand) are paired row by row, so neither side's unset clears what it
/// set under the other name. Rows the node itself sets are left out.
/// `style` finds a style's rows by name.
pub(crate) fn rows<'s>(
    attrs: &[Attr],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> Result<Option<(String, Vec<Attr>)>, LowerError> {
    Ok(rows_with_fallbacks(attrs, style)?.map(|(label, rows, _)| (label, rows)))
}

/// [`rows`], plus the `(name, span)` of every choice row where one style
/// omitted the attribute so an earlier compiler-implied row stays underneath.
pub(crate) fn rows_with_fallbacks<'s>(
    attrs: &[Attr],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> Result<Option<ClassRowsWithFallbacks>, LowerError> {
    let Some(c) = attrs.iter().find(|a| a.name == "class") else {
        return Ok(None);
    };
    let own = |name: &str| attrs.iter().any(|a| a.name == name);
    let style = |name: &str, span| -> Result<&'s [Attr], LowerError> {
        style(name).ok_or_else(|| LowerError {
            id: "lower-unknown-class",
            message: format!("`class={name}`: no `style {name}` in this file"),
            span,
        })
    };
    let orig_leaves = match syntax_class::leaves(&c.value) {
        Ok(leaves) => leaves,
        Err(ClassError::Invalid(_)) => {
            return err(
                "lower-class-name",
                "`class=` names a style declared with `style Name`, `none`, or chooses among styles: `class=(cond ? A : B)`",
                c.span,
            );
        }
        Err(ClassError::TooManyLeaves { count, limit, span }) => {
            return err(
                "lower-class-limit",
                format!("`class=` chooses among {count} style arms; at most {limit} are allowed"),
                span,
            );
        }
    };
    // Validate every referenced style before constant-folding so typos in
    // statically untaken arms are still reported.
    for leaf in &orig_leaves {
        if let ClassLeaf::Style(name, span) = leaf {
            let _ = style(name, *span)?;
        }
    }
    let folded = syntax_class::fold_expr(&c.value);
    match &folded {
        Expr::None(_) => Ok(Some(("none".to_string(), Vec::new(), BTreeSet::new()))),
        Expr::Ident(name, span) => {
            let rows = style(name, *span)?
                .iter()
                .filter(|s| !own(&s.name))
                .cloned()
                .collect();
            Ok(Some((name.clone(), rows, BTreeSet::new())))
        }
        Expr::Ternary(..) => {
            let folded_leaves = syntax_class::leaves(&folded).expect("folded class tree is valid");
            let mut names: Vec<&str> = Vec::new();
            let mut has_none = false;
            for leaf in &folded_leaves {
                match leaf {
                    ClassLeaf::Style(name, _) => {
                        if !names.contains(name) {
                            names.push(name);
                        }
                    }
                    ClassLeaf::None(_) => has_none = true,
                }
            }
            if names.is_empty() {
                return Ok(Some(("none".to_string(), Vec::new(), BTreeSet::new())));
            }
            let raw: Vec<(&str, &[Attr])> = names
                .iter()
                .map(|&name| Ok((name, style(name, c.span)?)))
                .collect::<Result<_, LowerError>>()?;
            let all: Vec<&Attr> = raw.iter().flat_map(|(_, attrs)| attrs.iter()).collect();
            let expanded: Vec<(&str, Vec<Attr>)> = raw
                .iter()
                .map(|&(name, attrs)| (name, by_row(attrs, &all)))
                .collect();
            let mut label_parts: Vec<&str> = names.clone();
            if has_none {
                label_parts.push("none");
            }
            let label = label_parts.join("/");
            let mut rows: Vec<Attr> = Vec::new();
            let mut fallbacks: BTreeSet<(String, Span)> = BTreeSet::new();
            for s in expanded.iter().flat_map(|(_, attrs)| attrs.iter()) {
                if own(&s.name) || rows.iter().any(|r| r.name == s.name) {
                    continue;
                }
                let lookup = |name: &str| {
                    expanded
                        .iter()
                        .find(|(n, _)| *n == name)
                        .and_then(|(_, attrs)| {
                            attrs
                                .iter()
                                .rfind(|r| r.name == s.name)
                                .map(|r| r.value.clone())
                        })
                };
                let omitted = has_none || names.iter().any(|name| lookup(name).is_none());
                // @ref LLP 1069.011 D12 — a prop has no `none` to fall to.
                let styleable = matches!(crate::tags::attr(&s.name), Some(crate::tags::AttrTarget::Prop(p)) if p.styleable());
                if styleable && omitted {
                    return err(
                        "lower-style-prop",
                        format!("`class=({label})`: `{}` is set by some styles and not others; set it in all or none", s.name),
                        s.span,
                    );
                }
                let value = build_row_expr(&folded, &lookup);
                if omitted && s.written {
                    fallbacks.insert((s.name.clone(), s.span));
                }
                rows.push(Attr { value, ..s.clone() });
            }
            Ok(Some((label, rows, fallbacks)))
        }
        _ => unreachable!("validated class tree"),
    }
}

/// Project one attribute across a validated `class=` choice tree, collapsing
/// identical literals bottom-up so shared rows stay static and redundant arms
/// disappear.
fn build_row_expr(tree: &Expr, lookup: &impl Fn(&str) -> Option<Expr>) -> Expr {
    match tree {
        Expr::Ident(name, span) => lookup(name).unwrap_or(Expr::None(*span)),
        Expr::None(span) => Expr::None(*span),
        Expr::Ternary(cond, yes, no, span) => {
            let va = build_row_expr(yes, lookup);
            let vb = build_row_expr(no, lookup);
            match (&va, &vb) {
                (Expr::Str(x, _), Expr::Str(y, _)) if x == y => va,
                (Expr::Number(x, _), Expr::Number(y, _)) if x == y => va,
                (Expr::Bool(x, _), Expr::Bool(y, _)) if x == y => va,
                (Expr::None(_), Expr::None(_)) => va,
                _ => Expr::Ternary(cond.clone(), Box::new(va), Box::new(vb), *span),
            }
        }
        _ => unreachable!("validated class tree"),
    }
}

/// `style`'s attributes in a class choice, `both` the two styles'
/// attributes together: each that writes a row another name among `both`
/// writes in the same state layer, as one attribute a row ([`longhands`]).
fn by_row(style: &[Attr], both: &[&Attr]) -> Vec<Attr> {
    let layer = |a: &Attr| {
        state_of(&a.name)
            .map(|(s, _)| format!(":{s}"))
            .or_else(|| media_of(&a.name).map(|(q, _)| format!("@media {q}")))
    };
    style
        .iter()
        .flat_map(|a| {
            let ids = crate::anatomy::rows_of(a);
            let shared = both.iter().any(|o| {
                o.name != a.name
                    && layer(o) == layer(a)
                    && crate::anatomy::rows_of(o).iter().any(|id| ids.contains(id))
            });
            shared
                .then(|| longhands(a))
                .flatten()
                .unwrap_or_else(|| vec![a.clone()])
        })
        .collect()
}

/// `a` as one attribute per row it writes, each named by the row's own
/// longhand and valued as `a`'s lowering projects it onto that row. `None`
/// where a row has no longhand, for `font` (whose shorthand also marks the
/// node), and for a computed value of a box shorthand, which only its own
/// lowering splits (`shorthands::computed_list`).
fn longhands(a: &Attr) -> Option<Vec<Attr>> {
    fn literal(e: &Expr) -> bool {
        match e {
            Expr::Str(..) | Expr::Number(..) | Expr::None(_) => true,
            Expr::Ternary(_, yes, no, _) => literal(yes) && literal(no),
            _ => false,
        }
    }
    enum Qual<'a> {
        Base,
        State(&'a str),
        Media(&'a str),
    }
    let (qual, name) = if let Some((s, row)) = state_of(&a.name) {
        (Qual::State(s), row)
    } else if let Some((q, row)) = media_of(&a.name) {
        (Qual::Media(q), row)
    } else {
        (Qual::Base, a.name.as_str())
    };
    let ids = crate::anatomy::rows_of(a);
    let values: Vec<Expr> = match tags::attr_valued(name, &a.value)? {
        AttrTarget::Styles([_]) => vec![a.value.clone()],
        AttrTarget::Styles(rows) if crate::values::four_sided(rows) => {
            match crate::shorthands::sides(name, &a.value).ok()? {
                Some(sides) => sides,
                None if literal(&a.value) => vec![a.value.clone(); rows.len()],
                None => return None,
            }
        }
        AttrTarget::Shorthand if name != "font" => (0..ids.len())
            .map(|i| crate::shorthands::component(&a.value, name, i).ok())
            .collect::<Option<_>>()?,
        AttrTarget::Flex => (0..ids.len())
            .map(|i| crate::values::flex_component(&a.value, i).ok())
            .collect::<Option<_>>()?,
        _ => return None,
    };
    ids.iter()
        .zip(values)
        .map(|(id, value)| {
            let longhand = crate::style_names::STYLE_NAMES
                .iter()
                .find(|(_, _, t)| matches!(t, AttrTarget::Styles(rows) if *rows == [*id]))?
                .0;
            let name = match qual {
                Qual::State(s) => contract_syntax::state::state_attr(&format!(":{s}"), longhand),
                Qual::Media(q) => media_attr(q, longhand),
                Qual::Base => longhand.to_string(),
            };
            Some(Attr {
                name,
                value,
                ..a.clone()
            })
        })
        .collect()
}

impl Lowerer<'_> {
    /// Whether an absolutely positioned box can be among `nodes` or under
    /// them (LLP 1074 T1): a `position` that is not a literal `static` or
    /// `relative`, its own or its class's; a component, a slot or a native
    /// view, whose insides aren't seen here; a canvas; a row that exits or
    /// moves in its layout (the web host takes a leaving row out of flow). A
    /// box that clips or transforms with none of these under it is the
    /// containing block of nothing, so it needs no `position: relative`.
    pub(crate) fn may_hold_absolute(&self, nodes: &[Node]) -> bool {
        nodes.iter().any(|n| match n {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                let class = self.class_rows(attrs).ok().flatten().map(|(_, rows)| rows);
                let rows = attrs.iter().chain(class.iter().flatten());
                let positioned = |a: &Attr| {
                    media_of(&a.name).map_or(a.name.as_str(), |(_, row)| row) == "position"
                        && !matches!(&a.value, Expr::Str(v, _) if v == "static" || v == "relative" || v == "sticky" || v == "fixed")
                };
                let moves = |a: &Attr| {
                    matches!(
                        a.name.as_str(),
                        "-exact-exit-animation" | "-exact-layout-transition"
                    )
                };
                rows.clone().any(|a| positioned(a) || moves(a))
                    || crate::tags::tag(tag).is_none()
                    || tag == "canvas"
                    || self.may_hold_absolute(children)
            }
            Node::Use { .. } | Node::Children { .. } => true,
            node => node
                .child_lists()
                .into_iter()
                .any(|list| self.may_hold_absolute(list)),
        })
    }
}
