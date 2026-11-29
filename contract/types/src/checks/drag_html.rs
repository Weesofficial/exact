//! `DataTransfer(html=…)`'s markup is the author's (LLP 1094.000 D19): a
//! string literal; a template whose every interpolation is markup,
//! `escapeHtml(e)`, `cssValue(e)`, a number or a boolean; `c ? m1 : m2` of
//! markup;
//! `xs.map(x => m).join(s)` by the roster's own `map` and `join`; a name a
//! `derive` binds to markup; or a call of a `fn` whose body is markup, its
//! parameters data. The expression is read as each component is inlined, so
//! a prop is what its caller binds. Each piece is read alone by
//! `exact_plan::read_piece`, which places each interpolation and keeps the
//! nesting rules across pieces, so data reaches the drag's formatted text
//! only as escaped text, an attribute's value or a declaration's value.

use super::{err, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Expr, Span, TemplatePart};
use exact_plan::{read_piece, Around, HtmlHole, HtmlPart};
use std::collections::BTreeSet;

/// Checks `value`, `html=`'s expression, as markup.
pub(super) fn check(value: &Expr, scope: &Scope, shapes: &Shapes) -> Result<(), TypeError> {
    let mut reader = Reader {
        scope,
        shapes,
        names: Vec::new(),
        fns: BTreeSet::new(),
        derives: BTreeSet::new(),
    };
    reader.markup(value, Around::default())
}

struct Reader<'a> {
    scope: &'a Scope,
    shapes: &'a Shapes,
    /// The names in scope inside the markup, innermost last: a `derive`'s
    /// value when it is markup to read where the name stands, else data.
    names: Vec<(String, Option<&'a Expr>)>,
    /// The `fn`s already read, each checked once, and the derives being
    /// read, so one that names itself ends.
    fns: BTreeSet<String>,
    derives: BTreeSet<String>,
}

impl<'a> Reader<'a> {
    fn markup(&mut self, e: &'a Expr, around: Around) -> Result<(), TypeError> {
        match e {
            Expr::Str(s, span) => piece(&[HtmlPart::Text(s)], around, *span).map(|_| ()),
            Expr::Template(parts, span) => self.template(parts, around, *span),
            Expr::Ternary(_, a, b, _) => {
                self.markup(a, around)?;
                self.markup(b, around)
            }
            Expr::Typed(inner, _, _) => self.markup(inner, around),
            Expr::Let {
                name, value, body, ..
            } => {
                // A derive's value is read where its name stands; one that is not markup is data
                let markup = self.is_markup(value, around).then_some(&**value);
                self.names.push((name.clone(), markup));
                let read = self.markup(body, around);
                self.names.pop();
                read
            }
            Expr::Ident(name, span) => match self.names.iter().rev().find(|(n, _)| n == name) {
                Some((_, Some(value))) => self.markup(value, around),
                Some((_, None)) => data(&format!("`{name}`"), *span),
                // A derive of the component is read where its name stands, once
                None => match (
                    self.scope.lookup(name),
                    self.shapes.derive_bodies.get(self.scope.component()),
                ) {
                    (Some((super::Ref::Derive(i), _)), Some(derives))
                        if self.derives.insert(name.clone()) =>
                    {
                        let read = self.markup(&derives[i as usize], around);
                        self.derives.remove(name);
                        read
                    }
                    _ => data(&format!("`{name}`"), *span),
                },
            },
            Expr::Call(join, args, span)
                if join == "join" && !self.shapes.fns.contains_key("join") =>
            {
                let [mapped, Expr::Str(separator, at)] = &args[..] else {
                    return data("a `join`", *span);
                };
                let Expr::Call(map, map_args, _) = mapped else {
                    return data("a `join` of no `map`", *span);
                };
                let [_, Expr::Arrow { params, body, .. }] = &map_args[..] else {
                    return data("a `join`", *span);
                };
                if map != "map" || self.shapes.fns.contains_key("map") {
                    return data("a `join` of no `map`", *span);
                }
                piece(&[HtmlPart::Text(separator)], around, *at)?;
                let depth = self.names.len();
                self.names.extend(params.iter().map(|p| (p.clone(), None)));
                let read = self.markup(body, around);
                self.names.truncate(depth);
                read
            }
            Expr::Call(name, _, span) if self.shapes.fn_bodies.contains_key(name) => {
                if !self.fns.insert(name.clone()) {
                    return Ok(());
                }
                let (params, body) = &self.shapes.fn_bodies[name];
                // The body is read in its own scope: the caller's names do not reach it
                let outer = std::mem::replace(
                    &mut self.names,
                    params.iter().map(|p| (p.clone(), None)).collect(),
                );
                let read = self.markup(body, around).map_err(|e| TypeError {
                    message: format!("{} (in `fn {name}`, called here)", e.message),
                    span: *span,
                    id: e.id,
                });
                self.names = outer;
                read
            }
            other => data(&describe(other), other.span()),
        }
    }

    /// Whether `e` reads as markup, without refusing it.
    fn is_markup(&mut self, e: &'a Expr, around: Around) -> bool {
        let fns = self.fns.clone();
        let read = self.markup(e, around).is_ok();
        self.fns = fns;
        read
    }

    fn template(
        &mut self,
        parts: &'a [TemplatePart],
        around: Around,
        span: Span,
    ) -> Result<(), TypeError> {
        let mut pieces = Vec::new();
        let mut nested: Vec<&'a Expr> = Vec::new();
        for part in parts {
            pieces.push(match part {
                TemplatePart::Text(text) => HtmlPart::Text(text),
                TemplatePart::Expr(e) if self.data(e).is_some() => {
                    HtmlPart::Hole(self.data(e).expect("matched"))
                }
                TemplatePart::Expr(e) => {
                    nested.push(e);
                    HtmlPart::Hole(HtmlHole::Markup(nested.len() - 1))
                }
            });
        }
        for (at, around) in piece(&pieces, around, span)? {
            self.markup(nested[at], around)?;
        }
        Ok(())
    }

    /// What data an interpolation gives: `escapeHtml(e)` or `cssValue(e)`
    /// by the roster's own, or a number or a boolean; `None` when it is not
    /// data the markup takes.
    fn data(&self, e: &Expr) -> Option<HtmlHole> {
        if let Expr::Call(name, args, _) = e {
            if args.len() == 1 && !self.shapes.fns.contains_key(name) {
                match name.as_str() {
                    "escapeHtml" => return Some(HtmlHole::Text),
                    "cssValue" => return Some(HtmlHole::Css),
                    _ => {}
                }
            }
        }
        // A name the markup binds is typed by no scope here: it is markup or data, never a number
        let bound =
            |e: &Expr| matches!(e, Expr::Ident(n, _) if self.names.iter().any(|(m, _)| m == n));
        let scalar = !bound(e)
            && infer(e, self.scope, self.shapes)
                .is_ok_and(|t| Ty::Number.unify(&t).is_some() || Ty::Bool.unify(&t).is_some());
        scalar.then_some(HtmlHole::Scalar)
    }
}

/// Reads one piece, and the elements around each markup interpolation in it.
fn piece(
    parts: &[HtmlPart],
    around: Around,
    span: Span,
) -> Result<Vec<(usize, Around)>, TypeError> {
    let mut nested = Vec::new();
    read_piece(parts, around, &mut |at, around| {
        nested.push((at, around));
        Ok(())
    })
    .or_else(|why| err("type-data-transfer", format!("`html=` {why}"), span))?;
    Ok(nested)
}

fn data(what: &str, span: Span) -> Result<(), TypeError> {
    err(
        "type-data-transfer",
        format!("`html=` interpolates {what}, which is data, so it could add markup of its own. Write `escapeHtml(…)` around it, which gives it as text, or `cssValue(…)` in a `style` declaration's value; markup is a literal, a template, a choice of markup, `xs.map(x => …).join(\"\")`, a derived name or a `fn` whose body is markup"),
        span,
    )
}

fn describe(e: &Expr) -> String {
    match e {
        Expr::Member(base, field, _) => match &**base {
            Expr::Ident(name, _) => format!("`{name}.{field}`"),
            _ => format!("a value's `{field}`"),
        },
        Expr::Call(name, _, _) => format!("`{name}(…)`"),
        Expr::Binary(..) => "an operation's result".into(),
        _ => "a value".into(),
    }
}
