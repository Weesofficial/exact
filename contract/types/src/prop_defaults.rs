//! Defaults for props and injects are checked in file scope before expansion.

use std::borrow::Cow;

use crate::{checks, enums, infer, Scope, Shapes, Sink, Ty, TypeError, Types};
use contract_syntax::{data_name, Component, Expr, File, Span};

/// Check every default where it is written, whether or not a use reads it. A
/// refused one becomes `?`, so the uses it fills do not repeat the refusal.
pub(crate) fn check(file: &mut Cow<'_, File>, types: &mut Types, sink: &mut Sink) {
    if file.vnext().is_none_or(|vn| vn.prop_defaults.is_empty()) {
        return;
    }
    let mut refused = Vec::new();
    for (ci, (c, ct)) in file.components.iter().zip(&types.components).enumerate() {
        let inputs = c.props.iter().chain(&c.injects);
        for (i, (p, want)) in inputs.zip(&ct.props).enumerate() {
            let inject = i >= c.props.len();
            if ci == 0 && !inject {
                continue; // Root props are refused as a group.
            }
            let Some(default) = file.prop_default(&c.name, &p.name) else {
                continue;
            };
            if let Err(e) = check_default(types, c, &p.name, want, default, inject) {
                sink.push(e);
                let unknown = Expr::Ident("?".into(), default.span());
                refused.push(((c.name.clone(), p.name.clone()), unknown));
                continue;
            }
            for expr in default.walk() {
                if let Expr::Call(_, _, span) = expr {
                    types.shapes.default_calls.insert(*span);
                }
            }
        }
    }
    if !refused.is_empty() {
        let vnext = file.to_mut().names.vnext_mut();
        vnext.prop_defaults.extend(refused);
    }
}

fn check_default(
    types: &Types,
    c: &Component,
    prop: &str,
    want: &Ty,
    default: &Expr,
    inject: bool,
) -> Result<(), TypeError> {
    let component = c.declared_name();
    let id = if inject { "type-provide" } else { "type-prop" };
    // Only a component declares actions, so no file-level value is one.
    if matches!(want, Ty::Action(_)) && !matches!(default, Expr::Hole(_)) {
        return Err(TypeError::new(
            id,
            if inject {
                format!("injected action `{prop}` takes no default. Provide it in an ancestor of `{component}`")
            } else {
                format!("`{prop}` is an `action` prop, which takes no default: only a component declares actions, and a default is read outside every component. Pass an action where `{component}` is used")
            },
            default.span(),
        ));
    }
    let scope = Scope::default();
    let have = infer(default, &scope, &types.shapes).map_err(|mut e| {
        if let Some(name) = unknown_name(default, &e) {
            const RULE: &str =
                "a prop's default reads only file-level names (`data`, `fn` and enum cases)";
            e.message = if inject {
                format!("the default of `{prop}` cannot read `{name}`. Use a file-level name or provide `{prop}` in an ancestor of `{component}`")
            } else if contract_syntax::members::declared(c).any(|(n, ..)| n == name) {
                format!("{RULE}, and `{name}` is declared in `{component}`. Read `{name}` in the body of `{component}`, or pass `{prop}` where `{component}` is used")
            } else {
                format!("unknown name `{name}`: {RULE}. Pass `{prop}` where `{component}` is used to give it any other value")
            };
        }
        e
    })?;
    if checks::accepts_expr(want, default, &have, &scope, &types.shapes) {
        return Ok(());
    }
    let kind = if inject { "inject" } else { "prop" };
    crate::err_for_type(
        &have,
        id,
        format!(
            "the default of `{prop}` is `{have}`, where the {kind} is declared `{want}`{}",
            enums::rejection(want, default)
        ),
        default.span(),
    )
}

/// The name in `default` that `e` could not resolve.
fn unknown_name<'a>(default: &'a Expr, e: &TypeError) -> Option<&'a str> {
    default.walk().find_map(|n| match n {
        Expr::Ident(name, span) if e.id == "type-unknown-name" && *span == e.span => {
            Some(name.as_str())
        }
        _ => None,
    })
}

impl Scope {
    /// A call copied from a default cannot name a component action or prop.
    pub(crate) fn call_binding(
        &self,
        name: &str,
        span: Span,
        shapes: &Shapes,
    ) -> Option<(crate::Ref, &Ty)> {
        self.lookup(name)
            .filter(|_| !shapes.default_calls.contains(&span))
    }
}

impl Shapes {
    /// The file `data` that `name` reads outside every binding.
    pub fn data(&self, name: &str) -> Option<&(Ty, std::sync::Arc<[u8]>)> {
        self.static_data.get(data_name(name))
    }
}
