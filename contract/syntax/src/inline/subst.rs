//! Capture-avoiding substitution of names by expressions (or by other
//! names), the one operation inlining is built from.
//!
//! A [`Subst`] holds its replacements by reference and the binders in force
//! where it is being applied. A binder hides a replacement of its own name;
//! when some replacement mentions the binder's name, the binder is renamed
//! apart — to `x@1`, a spelling no author can write — so an expression a
//! parent passes in can never be captured by a child's `match` or `let`.

use crate::ast::{
    EnumMatchArm, Expr, MatchPattern, OutcomeSubject, Stmt, StmtMatchArm, TemplatePart,
};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

pub(super) enum Replacement<'a> {
    Name(&'a str),
    Expr(&'a Expr),
}

pub(super) trait SubstitutionValue: Clone {
    fn replacement(&self) -> Replacement<'_>;
    /// Add the names that occur free in the replacement.
    fn free_names(&self, out: &mut BTreeSet<String>);
}

impl SubstitutionValue for String {
    fn replacement(&self) -> Replacement<'_> {
        Replacement::Name(self)
    }
    fn free_names(&self, out: &mut BTreeSet<String>) {
        out.insert(self.clone());
    }
}

impl SubstitutionValue for Expr {
    fn replacement(&self) -> Replacement<'_> {
        match self {
            Expr::Ident(name, _) => Replacement::Name(name),
            expr => Replacement::Expr(expr),
        }
    }
    fn free_names(&self, out: &mut BTreeSet<String>) {
        free_names(self, &mut Vec::new(), out)
    }
}

/// A named operation addresses the whole lifted resource. For a row use
/// remember the first such reference, including through a slot fill.
#[derive(Clone, Default)]
pub(super) struct Resources {
    pub names: BTreeMap<String, String>,
    pub row_operation: Option<std::rc::Rc<OnceCell<String>>>,
}

/// Replacements by name, applied under the binders in force.
pub(super) struct Subst<'m, T> {
    map: &'m BTreeMap<String, T>,
    /// Every name free in some replacement, computed at the first binder.
    free: OnceCell<BTreeSet<String>>,
    /// Binders in force, innermost last: each hides its name's replacement,
    /// and a renamed one replaces its name by the new spelling.
    binders: Vec<(String, Option<String>)>,
    /// Whether a call's name is replaced too. Renamed locals (a view's loop
    /// and `match` variables) are values, never callable, so a call that
    /// spells one names a function (`t("key")` beside `for t in …`).
    calls: bool,
    /// Value props, injects, states, device facts and derives replace value
    /// reads only, even when a derive's body looks like a curried action.
    pub(super) value_only: &'m BTreeSet<String>,
    /// Declared constructors keep their head when called with named fields.
    records: &'m BTreeSet<String>,
    /// What a called action's body is substituted with past its parameters'
    /// `let`s (LLP 1089 D2): nothing, when this substitution is of the
    /// caller's own names, which the callee never reads; the component's
    /// names, when lifting substitutes them into caller and callee alike.
    callee: Option<&'m BTreeMap<String, T>>,
    /// Route-component resources lifted into visit-keyed root `each` resources:
    /// `pending(r)`, `failed(r)`, `failure(r)` and `refresh r` name the lifted
    /// resource identifier even though value reads of `r` expand to the
    /// visit-lookup expression.
    pub(super) resources: Option<&'m Resources>,
}

impl<'m, T: SubstitutionValue> Subst<'m, T> {
    pub(super) fn new(map: &'m BTreeMap<String, T>, records: &'m BTreeSet<String>) -> Self {
        static EMPTY: BTreeSet<String> = BTreeSet::new();
        Subst {
            map,
            free: OnceCell::new(),
            binders: Vec::new(),
            calls: true,
            value_only: &EMPTY,
            records,
            callee: None,
            resources: None,
        }
    }

    pub(super) fn with_resources(mut self, resources: &'m Resources) -> Self {
        if !resources.names.is_empty() {
            self.resources = Some(resources);
        }
        self
    }

    fn resource_name(&self, name: &str) -> Option<&str> {
        if self.binders.iter().any(|(b, _)| b == name) {
            return None;
        }
        let resources = self.resources?;
        let root = resources.names.get(name)?;
        if let Some(first) = &resources.row_operation {
            first.get_or_init(|| name.to_owned());
        }
        Some(root)
    }

    /// The same substitution, and `map` into the bodies of the calls it
    /// meets: the component's own names, which a callee of the same
    /// component reads as its caller does.
    pub(super) fn into_calls(self, map: &'m BTreeMap<String, T>) -> Self {
        Subst {
            callee: Some(map),
            ..self
        }
    }

    /// Renamed values only: a call's head names a function, never these.
    pub(super) fn values(map: &'m BTreeMap<String, T>, records: &'m BTreeSet<String>) -> Self {
        Subst {
            calls: false,
            ..Self::new(map, records)
        }
    }

    /// File-level defaults cannot capture a component's local binders.
    pub(super) fn shadow(&mut self, name: &str) {
        if self.map.contains_key(name) {
            self.binders.push((name.to_owned(), None));
        }
    }

    pub(super) fn with_value_only(mut self, names: &'m BTreeSet<String>) -> Self {
        self.value_only = names;
        self
    }

    /// The replacements, for a view's substitution (no binder is in force
    /// over a view: its binders are renamed apart, never entered).
    pub(super) fn map(&self) -> &'m BTreeMap<String, T> {
        debug_assert!(self.binders.is_empty());
        self.map
    }

    fn get(&self, name: &str) -> Option<Replacement<'_>> {
        for (bound, spelled) in self.binders.iter().rev() {
            if bound == name {
                return spelled.as_deref().map(Replacement::Name);
            }
        }
        self.map.get(name).map(SubstitutionValue::replacement)
    }

    /// A value binder protects call heads from prop substitution but cannot
    /// rename them. Freshening appends `@…`, retaining the authored name so
    /// later substitutions can preserve that protection.
    fn binds_call(&self, name: &str) -> bool {
        self.binders.iter().any(|(bound, _)| {
            bound == name
                || bound
                    .split_once('@')
                    .is_some_and(|(authored, _)| authored == name)
        })
    }

    fn free(&self) -> &BTreeSet<String> {
        self.free.get_or_init(|| {
            let mut out = BTreeSet::new();
            for value in self.map.values() {
                value.free_names(&mut out);
            }
            out
        })
    }

    fn introduced(&self, name: &str) -> bool {
        self.binders
            .iter()
            .any(|(_, spelled)| spelled.as_deref() == Some(name))
    }

    /// Enter a binder `var` whose scope mentions a name when `occurs` says
    /// so; returns the binder's spelling in the result. Renaming whenever a
    /// replacement mentions `var` is conservative and always correct.
    fn enter(&mut self, var: &str, occurs: &dyn Fn(&str) -> bool) -> String {
        let spelled = if self.free().contains(var) || self.introduced(var) {
            (1u32..)
                .map(|k| format!("{var}@{k}"))
                .find(|c| !occurs(c) && !self.free().contains(c) && !self.introduced(c))
                .expect("an unused binder name")
        } else {
            var.to_owned()
        };
        let renamed = (spelled != var).then(|| spelled.clone());
        self.binders.push((var.to_owned(), renamed));
        spelled
    }

    fn leave(&mut self) {
        self.binders.pop();
    }
}

/// Keep the request and continuation scopes separate when lifting a child.
/// A prop may be supplied by a root variable with the same name as either binder.
pub(super) fn subst_request(
    r: &super::ResourceDecl,
    s: &mut Subst<'_, Expr>,
) -> (Vec<Expr>, Option<crate::ResourcePages>) {
    let mut pages = r.pages.clone();
    if let Some(p) = &mut pages {
        p.cursor = s.enter(&p.cursor, &|n| r.args.iter().any(|a| occurs(a, n)));
    }
    let args = r.args.iter().map(|a| subst_expr(a, s)).collect();
    if let Some(p) = &mut pages {
        s.leave();
        p.page = s.enter(&p.page, &|n| occurs(&p.next, n));
        if let Some(prev) = &mut p.prev {
            *prev = s.enter(prev, &|n| occurs(&p.next, n));
        }
        p.next = subst_expr(&p.next, s);
        if p.prev.is_some() {
            s.leave();
        }
        s.leave();
    }
    (args, pages)
}

/// `e` with renamed locals substituted: every reference, but no call's name.
pub(super) fn renamed_locals(e: &Expr, map: &BTreeMap<String, String>) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    // No call's head is replaced here, so no record constructor need be known.
    let none = BTreeSet::new();
    let mut s = Subst::new(map, &none);
    s.calls = false;
    subst_expr(e, &mut s)
}

/// Substitute value identifiers in `e` using `map` (never rewriting call heads or
/// shadowed binders). Used for derive-hygiene template substitution in `a11y-merge`.
pub fn subst_values(e: &Expr, map: &BTreeMap<String, Expr>) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    let none = BTreeSet::new();
    let mut s = Subst::new(map, &none);
    s.calls = false;
    subst_expr(e, &mut s)
}

/// `e` with `map` substituted, for a one-off substitution; a call naming one
/// of `records` keeps its head.
#[cfg(test)]
pub(super) fn substituted<T: SubstitutionValue>(
    e: &Expr,
    map: &BTreeMap<String, T>,
    records: &BTreeSet<String>,
) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    subst_expr(e, &mut Subst::new(map, records))
}

/// Substitute prop names by argument expressions. A curried handler
/// `prop(args)` where the prop's argument is an action `f` or `f(a…)`
/// becomes `f(a…, args)`.
pub(super) fn subst_expr<T: SubstitutionValue>(e: &Expr, s: &mut Subst<'_, T>) -> Expr {
    if s.map.is_empty() && s.binders.is_empty() {
        return e.clone();
    }
    match e {
        Expr::Ident(n, span) => match s.get(n) {
            // Renaming a child state does not move its reference to the use
            // site. Keep the expression's source span for diagnostics.
            Some(Replacement::Name(name)) => Expr::Ident(name.to_owned(), *span),
            Some(Replacement::Expr(r)) => r.clone(),
            None => e.clone(),
        },
        Expr::Call(n, args, span) => {
            if s.resources.is_some()
                && args.len() == 1
                && crate::scope::STATUS_CALLS.contains(&n.as_str())
            {
                if let [Expr::Ident(target, target_span)] = args.as_slice() {
                    if let Some(lifted) = s.resource_name(target) {
                        return Expr::Call(
                            n.clone(),
                            vec![Expr::Ident(lifted.to_owned(), *target_span)],
                            *span,
                        );
                    }
                }
            }
            let args: Vec<Expr> = if args.is_empty() {
                Vec::new()
            } else {
                args.iter().map(|a| subst_expr(a, s)).collect()
            };
            // Named fields belong to a constructor even when an action prop shares its name.
            if !s.calls
                || matches!(args.first(), Some(Expr::NamedArg(..)))
                || s.value_only.contains(n)
                || s.binds_call(n)
                || (s.records.contains(n)
                    && crate::scope::record_call(&args, false, || s.map.contains_key(n)))
            {
                return Expr::Call(n.clone(), args, *span);
            }
            match s.get(n) {
                Some(Replacement::Name(f)) => Expr::Call(f.to_owned(), args, *span),
                Some(Replacement::Expr(Expr::Call(f, first, _))) => {
                    let mut all = first.clone();
                    all.extend(args);
                    Expr::Call(f.clone(), all, *span)
                }
                // Types refuses a non-callable action binding at its supplier.
                // Keep that value instead of leaving an unknown callee here.
                Some(Replacement::Expr(value)) => value.clone(),
                _ => Expr::Call(n.clone(), args, *span),
            }
        }
        Expr::Member(o, f, span) => Expr::Member(Box::new(subst_expr(o, s)), f.clone(), *span),
        Expr::RecordUpdate { base, fields, span } => Expr::RecordUpdate {
            base: Box::new(subst_expr(base, s)),
            fields: fields.iter().map(|a| subst_expr(a, s)).collect(),
            span: *span,
        },
        Expr::Typed(value, ty, span) => {
            Expr::Typed(Box::new(subst_expr(value, s)), ty.clone(), *span)
        }
        Expr::NamedArg(n, value, span) => {
            Expr::NamedArg(n.clone(), Box::new(subst_expr(value, s)), *span)
        }
        Expr::Some(x, span) => Expr::Some(Box::new(subst_expr(x, s)), *span),
        Expr::Unary(op, x, span) => Expr::Unary(*op, Box::new(subst_expr(x, s)), *span),
        Expr::Binary(op, a, b, span) => Expr::Binary(
            *op,
            Box::new(subst_expr(a, s)),
            Box::new(subst_expr(b, s)),
            *span,
        ),
        Expr::Ternary(a, b, c, span) => Expr::Ternary(
            Box::new(subst_expr(a, s)),
            Box::new(subst_expr(b, s)),
            Box::new(subst_expr(c, s)),
            *span,
        ),
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => {
            let subject = Box::new(subst_expr(subject, s));
            let none = Box::new(subst_expr(none, s));
            let var = s.enter(var, &|name| occurs(some, name));
            let some = Box::new(subst_expr(some, s));
            s.leave();
            Expr::Match {
                subject,
                var,
                some,
                none,
                span: *span,
            }
        }
        Expr::ParseId {
            entity,
            carrier,
            expr,
            span,
        } => Expr::ParseId {
            entity: entity.clone(),
            carrier: *carrier,
            expr: Box::new(subst_expr(expr, s)),
            span: *span,
        },
        Expr::EnumVariant {
            enum_name,
            variant,
            args,
            span,
        } => Expr::EnumVariant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            args: args.iter().map(|a| subst_expr(a, s)).collect(),
            span: *span,
        },
        Expr::OutcomeIs {
            subject,
            variant,
            span,
        } => {
            if let Expr::Ident(target, target_span) = subject.as_ref() {
                if let Some(lifted) = s.resource_name(target) {
                    return Expr::OutcomeIs {
                        subject: Box::new(Expr::Ident(lifted.to_owned(), *target_span)),
                        variant: *variant,
                        span: *span,
                    };
                }
            }
            Expr::OutcomeIs {
                subject: Box::new(subst_expr(subject, s)),
                variant: *variant,
                span: *span,
            }
        }
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => {
            let subject = Box::new(subst_expr(subject, s));
            let outcome = outcome.as_ref().map(|o| subst_outcome_subject(o, s));
            let arms = arms
                .iter()
                .map(|arm| {
                    let (pattern, entered) = subst_pattern(&arm.pattern, s, &|n| {
                        occurs(&arm.body, n) || arm.pattern.bindings().iter().any(|q| q == n)
                    });
                    let body = subst_expr(&arm.body, s);
                    for _ in 0..entered {
                        s.leave();
                    }
                    EnumMatchArm {
                        pattern,
                        body,
                        span: arm.span,
                    }
                })
                .collect();
            Expr::EnumMatch {
                subject,
                outcome,
                arms,
                span: *span,
            }
        }
        Expr::Let {
            name,
            value,
            body,
            span,
        } => {
            let value = Box::new(subst_expr(value, s));
            let name = s.enter(name, &|n| occurs(body, n));
            let body = Box::new(subst_expr(body, s));
            s.leave();
            Expr::Let {
                name,
                value,
                body,
                span: *span,
            }
        }
        Expr::Arrow { params, body, span } => {
            let spelled: Vec<String> = params
                .iter()
                .map(|p| s.enter(p, &|n| occurs(body, n) || params.iter().any(|q| q == n)))
                .collect();
            let body = Box::new(subst_expr(body, s));
            for _ in params {
                s.leave();
            }
            Expr::Arrow {
                params: spelled,
                body,
                span: *span,
            }
        }
        Expr::Template(parts, span) => Expr::Template(
            parts
                .iter()
                .map(|p| match p {
                    TemplatePart::Text(t) => TemplatePart::Text(t.clone()),
                    TemplatePart::Expr(x) => TemplatePart::Expr(subst_expr(x, s)),
                })
                .collect(),
            *span,
        ),
        Expr::List(items, span) => {
            Expr::List(items.iter().map(|x| subst_expr(x, s)).collect(), *span)
        }
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_) | Expr::Hole(_) => {
            e.clone()
        }
    }
}

pub(super) fn subst_outcome_subject<T: SubstitutionValue>(
    o: &OutcomeSubject,
    s: &mut Subst<'_, T>,
) -> Box<OutcomeSubject> {
    // A lifted route resource by its lifted name; otherwise the name the
    // subject itself is renamed to, so a child's own mutation or resource
    // matched by outcome names the root row its use owns (`saved#2`).
    let name = match s.resource_name(&o.name) {
        Some(lifted) => lifted.to_owned(),
        None => match s.get(&o.name) {
            Some(Replacement::Name(name)) => name.to_owned(),
            Some(Replacement::Expr(Expr::Ident(name, _))) => name.clone(),
            _ => o.name.clone(),
        },
    };
    let gate = o.gate.as_deref().map(|g| Box::new(subst_expr(g, s)));
    Box::new(OutcomeSubject {
        name,
        is_mutation: o.is_mutation,
        gate,
    })
}

fn subst_pattern<T: SubstitutionValue>(
    pattern: &MatchPattern,
    s: &mut Subst<'_, T>,
    occurs_fn: &dyn Fn(&str) -> bool,
) -> (MatchPattern, usize) {
    match pattern {
        MatchPattern::Variant {
            qualifier,
            variant,
            bindings,
        } => {
            let mut entered = 0;
            let new_bindings = bindings
                .iter()
                .map(|b| {
                    if b == "_" {
                        b.clone()
                    } else {
                        entered += 1;
                        s.enter(b, occurs_fn)
                    }
                })
                .collect();
            (
                MatchPattern::Variant {
                    qualifier: qualifier.clone(),
                    variant: variant.clone(),
                    bindings: new_bindings,
                },
                entered,
            )
        }
        MatchPattern::StrLits(lits) => (MatchPattern::StrLits(lits.clone()), 0),
        MatchPattern::Wildcard => (MatchPattern::Wildcard, 0),
    }
}

/// A child action's body, its names substituted: assignment targets renamed
/// with `names`, expressions through `s` (props, injects, renamed states
/// and actions, derives as expressions). A `let` binds for the rest of its
/// block (LLP 1035.005.000 D2) and is renamed apart, as a `match` binding
/// is, when a replacement mentions its name.
pub(super) fn subst_stmts(
    stmts: &[Stmt],
    s: &mut Subst<'_, Expr>,
    names: &BTreeMap<String, String>,
) -> Vec<Stmt> {
    let mut lets = 0;
    let out = stmts
        .iter()
        .enumerate()
        .map(|(i, st)| match st {
            Stmt::Let { name, expr, span } => {
                let expr = subst_expr(expr, s);
                let rest = &stmts[i + 1..];
                let name = s.enter(name, &|n| rest.iter().any(|st| stmt_occurs(st, n)));
                lets += 1;
                Stmt::Let {
                    name,
                    expr,
                    span: *span,
                }
            }
            Stmt::Assign { target, expr, span } => Stmt::Assign {
                target: names.get(target).cloned().unwrap_or_else(|| target.clone()),
                expr: subst_expr(expr, s),
                span: *span,
            },
            Stmt::Command { name, args, span } => Stmt::Command {
                name: name.clone(),
                args: args.iter().map(|a| subst_expr(a, s)).collect(),
                span: *span,
            },
            Stmt::Send {
                target,
                source,
                args,
                span,
            } => Stmt::Send {
                // A component-owned mutation sends to its use's own row.
                target: names.get(target).cloned().unwrap_or_else(|| target.clone()),
                source: source.clone(),
                args: args.iter().map(|a| subst_expr(a, s)).collect(),
                span: *span,
            },
            Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {
                st.rename_resource(|target| {
                    if let Some(lifted) = s.resource_name(target) {
                        lifted.to_owned()
                    } else {
                        match s.get(target) {
                            Some(Replacement::Name(name)) => name.to_owned(),
                            Some(Replacement::Expr(Expr::Ident(name, _))) => name.clone(),
                            _ => target.to_owned(),
                        }
                    }
                })
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                span,
            } => Stmt::If {
                cond: subst_expr(cond, s),
                then: subst_stmts(then, s, names),
                otherwise: subst_stmts(otherwise, s, names),
                span: *span,
            },
            Stmt::Match {
                subject,
                some,
                none,
                span,
            } => {
                let subject = subst_expr(subject, s);
                let none = subst_stmts(none, s, names);
                let var = s.enter(&some.0, &|name| {
                    some.1.iter().any(|st| stmt_occurs(st, name))
                });
                let body = subst_stmts(&some.1, s, names);
                s.leave();
                Stmt::Match {
                    subject,
                    some: (var, body),
                    none,
                    span: *span,
                }
            }
            Stmt::MatchArms {
                subject,
                outcome,
                arms,
                span,
            } => {
                let subject = subst_expr(subject, s);
                let outcome = outcome.as_ref().map(|o| subst_outcome_subject(o, s));
                let arms = arms
                    .iter()
                    .map(|arm| {
                        let (pattern, entered) = subst_pattern(&arm.pattern, s, &|n| {
                            arm.body.iter().any(|st| stmt_occurs(st, n))
                                || arm.pattern.bindings().iter().any(|q| q == n)
                        });
                        let body = subst_stmts(&arm.body, s, names);
                        for _ in 0..entered {
                            s.leave();
                        }
                        StmtMatchArm {
                            pattern,
                            body,
                            span: arm.span,
                        }
                    })
                    .collect();
                Stmt::MatchArms {
                    subject,
                    outcome,
                    arms,
                    span: *span,
                }
            }
            // The arguments, and the parameters' `let`s that bind them, are
            // the caller's expressions. The rest of the body is the callee's,
            // closed over the caller's names (LLP 1089 D2), so a
            // substitution of those stops at the `let`s; lifting carries the
            // component's own names on into it.
            Stmt::Call {
                action,
                args,
                body,
                authored,
                curried,
                binding,
                span,
            } => {
                let params = args.len().min(body.len());
                let mut inner: Vec<Stmt> = body[..params]
                    .iter()
                    .map(|st| match st {
                        Stmt::Let { name, expr, span } => Stmt::Let {
                            name: name.clone(),
                            expr: subst_expr(expr, s),
                            span: *span,
                        },
                        other => other.clone(),
                    })
                    .collect();
                match s.callee {
                    Some(map) => {
                        let mut deep = Subst::new(map, s.records)
                            .with_value_only(s.value_only)
                            .into_calls(map);
                        deep.resources = s.resources;
                        deep.calls = s.calls;
                        inner.extend(subst_stmts(&body[params..], &mut deep, names));
                    }
                    None => inner.extend(body[params..].iter().cloned()),
                }
                Stmt::Call {
                    action: names.get(action).cloned().unwrap_or_else(|| action.clone()),
                    args: args.iter().map(|a| subst_expr(a, s)).collect(),
                    body: inner,
                    authored: *authored,
                    curried: *curried,
                    binding: *binding,
                    span: *span,
                }
            }
        })
        .collect();
    for _ in 0..lets {
        s.leave();
    }
    out
}

/// Add the names free in `e` (a call's head included: substitution
/// replaces it too), skipping those `bound` holds.
fn free_names(e: &Expr, bound: &mut Vec<String>, out: &mut BTreeSet<String>) {
    if let Expr::Ident(n, _) | Expr::Call(n, _, _) = e {
        if !bound.contains(n) {
            out.insert(n.clone());
        }
    }
    for (child, binds) in e.scoped_operands() {
        let depth = bound.len();
        bound.extend(binds.iter().map(String::from));
        free_names(child, bound, out);
        bound.truncate(depth);
    }
}

/// Whether `name` is written anywhere in `e`, free or bound.
fn occurs(e: &Expr, name: &str) -> bool {
    let here = match e {
        Expr::Ident(n, _) | Expr::Call(n, _, _) => n == name,
        _ => false,
    };
    here || e
        .scoped_operands()
        .any(|(child, binds)| binds.contains(name) || occurs(child, name))
}

pub(super) fn stmt_occurs(st: &Stmt, name: &str) -> bool {
    match st {
        Stmt::Assign { target, expr, .. } => target == name || occurs(expr, name),
        Stmt::Let { name: n, expr, .. } => n == name || occurs(expr, name),
        Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
            args.iter().any(|a| occurs(a, name))
        }
        Stmt::Call { args, body, .. } => {
            args.iter().any(|a| occurs(a, name)) || body.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => false,
        Stmt::If {
            cond,
            then,
            otherwise,
            ..
        } => {
            occurs(cond, name)
                || then.iter().any(|s| stmt_occurs(s, name))
                || otherwise.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::Match {
            subject,
            some,
            none,
            ..
        } => {
            some.0 == name
                || occurs(subject, name)
                || some.1.iter().any(|s| stmt_occurs(s, name))
                || none.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::MatchArms {
            subject,
            outcome,
            arms,
            ..
        } => {
            occurs(subject, name)
                || outcome
                    .as_ref()
                    .and_then(|o| o.gate.as_ref())
                    .is_some_and(|g| occurs(g, name))
                || arms.iter().any(|arm| {
                    arm.pattern.bindings().iter().any(|b| b == name)
                        || arm.body.iter().any(|s| stmt_occurs(s, name))
                })
        }
    }
}
