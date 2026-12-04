//! Where an action may be held. A prop or an inject of type `action` is an
//! action reference the use site supplies (LLP 1006 §2); nothing else holds
//! one, the plan has no type for an action as a value, and none is compared.

use crate::{ComponentTypes, Shapes, Sink, Ty, TypeError};
use contract_syntax::{Component, Expr, Span, TypeExpr};

impl Shapes {
    /// Resolve a written type that holds a value (a shape's field, a state,
    /// a resource's or mutation's shape, a parameter), refusing `action`
    /// anywhere in it. `holder` names the declaration for the refusal.
    pub fn resolve_value(&self, t: &TypeExpr, holder: &str) -> Result<Ty, TypeError> {
        match self.action_in(t) {
            Some(span) => Err(refusal(&format!("{holder} cannot hold an action"), span)),
            None => self.resolve(t),
        }
    }

    fn action_in(&self, mut t: &TypeExpr) -> Option<Span> {
        loop {
            match t {
                TypeExpr::Named(n, span) => {
                    return (n == "action" && !self.map.contains_key(n)).then_some(*span);
                }
                TypeExpr::Option(inner, _) | TypeExpr::List(inner, _) => t = inner,
                TypeExpr::Enum(..) => return None,
            }
        }
    }
}

/// `[…]`'s item or `some(…)`'s value `x`, of type `t`, refused when it is
/// an action.
pub(crate) fn value(t: &Ty, x: &Expr, holder: &str) -> Result<(), TypeError> {
    match (t, x) {
        (Ty::Action(_), Expr::Ident(name, span)) => Err(refusal(
            &format!("`{name}` is an action, which {holder} cannot hold"),
            *span,
        )),
        (Ty::Action(_), _) => Err(refusal(
            &format!("{holder} cannot hold an action"),
            x.span(),
        )),
        _ => Ok(()),
    }
}

/// The expanded root's derives, of types `types`, each refused where it
/// holds an action. Lowering keeps a derive of the root as a value, which
/// the plan has no type for; a used child's derive that holds one is
/// substituted where it binds it and is not checked here.
pub(crate) fn root_derives(root: &Component, types: &ComponentTypes, sink: &mut Sink) {
    for (d, t) in root.derives.iter().zip(&types.derives) {
        sink.keep_unit(value(t, &d.expr, "a derive of the root"));
    }
}

/// `==` or `!=` on operands of types `ta` and `tb`, refused when they are
/// actions: an action is code, not a value, so it has no equality.
pub(crate) fn compared(ta: &Ty, tb: &Ty, span: Span) -> Result<(), TypeError> {
    match ta.unify(tb) {
        Some(Ty::Action(_)) => Err(TypeError {
            id: "type-operand",
            message: format!(
                "cannot compare `{ta}` with `{tb}`: an action is code, not a value, and has no equality"
            ),
            span,
        }),
        _ => Ok(()),
    }
}

fn refusal(lead: &str, span: Span) -> TypeError {
    TypeError {
        id: "type-action-held",
        message: format!(
            "{lead}: an action is passed to a component only as a prop or an inject (`run: action` under `props`) and bound by a handler (`press=run`); to act on a row, write one action that takes the row's id (`press=open(item.id)`)"
        ),
        span,
    }
}
