//! Sharing a body changes its storage. Every use still pays the inline work budget.
use super::{
    compile_value, err, Asm, BinOp, Expr, FnBudget, LowerError, Lowerer, Ref, Scope, Span, Ty,
    UnOp, MAX_FN_STEPS,
};
use contract_syntax::{Component, File, FnDecl};
use contract_types::Shapes;

// Size of the inline arithmetic, excluding arguments and their bindings.
fn arithmetic_bytes(f: &FnDecl, shapes: &Shapes) -> Option<usize> {
    let (params, ret) = shapes.fns.get(&f.name)?;
    if params.is_empty()
        || params.len() > u16::MAX as usize
        || params.iter().chain([ret]).any(|t| *t != Ty::Number)
    {
        return None;
    }
    let mut bytes = 0;
    for expr in f.body.walk() {
        bytes += match expr {
            Expr::Number(..) => 9,
            Expr::Ident(name, _) if f.params.iter().any(|p| p.name == *name) => 3,
            Expr::Unary(UnOp::Neg, ..)
            | Expr::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem, ..) => 1,
            _ => return None,
        };
    }
    Some(bytes)
}

impl FnBudget {
    pub(crate) fn new(
        file: &File,
        root: &Component,
        compiled: Option<&crate::components::Prepared>,
        shapes: &Shapes,
    ) -> Self {
        // EXCL readers admit only the collection body tables.
        if !file.collections().is_empty() {
            return Self::default();
        }
        let mut candidates: std::collections::HashMap<_, _> = file
            .fns
            .iter()
            .filter_map(|f| {
                let bytes = arithmetic_bytes(f, shapes)?;
                // A forwarded argument can cost a LoadLocal where inlining reused the local.
                let saving = bytes.checked_sub(5 + 3 * f.params.len())?;
                Some((f.name.as_str(), (bytes, saving, 0usize)))
            })
            .collect();
        let mut budget = Self::default();
        if !candidates.is_empty() {
            // Count a retained component once per emitted body, regardless of its use count.
            let mut bodies = vec![root];
            if let Some(prep) = compiled {
                let called: std::collections::HashMap<_, _> =
                    prep.called.iter().map(|c| (&c.name, c)).collect();
                bodies.extend(prep.defs.keys().map(|(name, _)| called[name]));
            }
            for e in contract_types::routes::component_expressions(bodies.into_iter()) {
                if let Expr::Call(name, _, _) = e {
                    if let Some((_, _, count)) = candidates.get_mut(name.as_str()) {
                        *count += 1;
                    }
                }
            }
            // Budget for the whole extension even when another table already
            // pays for the 17-byte header. Directory, digest, row and Return
            // cost another 4 + 9 + 10 + 1 bytes.
            for (name, (bytes, saving, count)) in candidates {
                if count.saturating_mul(saving) > bytes + 41 {
                    budget.shared.insert(name.to_owned(), None);
                }
            }
        }
        budget
    }

    pub(super) fn charge(&mut self, steps: u32, span: Span) -> Result<(), LowerError> {
        if steps > MAX_FN_STEPS - self.steps {
            return err(
                "lower-fn-size",
                format!("`fn` expansion exceeded {MAX_FN_STEPS} steps: move shared work into a `derive`"),
                span,
            );
        }
        self.steps += steps;
        Ok(())
    }
}

pub(super) fn call(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    f: &FnDecl,
    span: Span,
) -> Result<Ty, LowerError> {
    let id = if let Some((id, steps)) = l.fn_budget.shared[&f.name] {
        l.fn_budget.charge(steps, span)?;
        id
    } else {
        let params = f
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| (p.name.clone(), Ref::Local(i as u32), Ty::Number))
            .collect();
        let mut scope = Scope::default();
        scope.push(params);
        let arity = f.params.len() as u16;
        let mut body = Asm::new();
        let before = l.fn_budget.steps;
        let mut locals = arity;
        compile_value(l, &mut body, &f.body, &scope, &mut locals, false)?;
        let code = l.b.code(body);
        let id = l.b.function(arity, code);
        let cost = l.fn_budget.steps - before;
        l.fn_budget.shared.insert(f.name.clone(), Some((id, cost)));
        id
    };
    asm.call_fn(id);
    Ok(Ty::Number)
}
