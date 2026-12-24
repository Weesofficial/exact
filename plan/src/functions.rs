//! Compiled-once Contract `fn` bodies: what a `CallFn` may run.
#[cfg(exact_functions)]
use crate::{bytecode, code_pool, Opcode, PlanError};
use crate::{Code, Plan};

impl Plan {
    /// Visit all code, including arithmetic interpreted directly by the call handler.
    #[inline]
    pub fn each_code(&self, f: &mut dyn FnMut(Code)) {
        self.each_step_body(f);
        #[cfg(exact_functions)]
        for row in &self.functions {
            f(row.body);
        }
    }

    /// A function body is arithmetic over its own arguments: numbers,
    /// argument loads and the number operators, ending in one `Return`. It
    /// makes no call, jump or callback, so a call costs what the expression
    /// it replaces costs, and no host needs more than the opcodes it lists.
    #[cfg(exact_functions)]
    pub(crate) fn validate_functions_in(
        &self,
        code: &mut code_pool::CodeReader<'_>,
    ) -> Result<(), PlanError> {
        for (i, row) in self.functions.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "functions",
                row: i as u32,
                field,
            };
            if row.arity == 0 {
                return Err(bad("arity"));
            }
            let bytes = code.get(row.body).ok_or(bad("body"))?;
            let (mut depth, mut returned) = (0usize, false);
            let mut ops = bytecode::instructions(&bytes).peekable();
            while let Some(op) = ops.next() {
                let op = op.map_err(|_| bad("body"))?;
                let (pops, pushes) = match op.op {
                    Opcode::Number if op.number.is_finite() => (0, 1),
                    Opcode::LoadLocal if op.args[0] < u64::from(row.arity) => (0, 1),
                    Opcode::Neg => (1, 1),
                    Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Rem => (2, 1),
                    Opcode::Return if ops.peek().is_none() && depth == 1 => (1, 0),
                    _ => return Err(bad("body")),
                };
                returned = op.op == Opcode::Return;
                depth = depth.checked_sub(pops).ok_or(bad("body"))? + pushes;
            }
            if !returned {
                return Err(bad("body"));
            }
        }
        Ok(())
    }
}
