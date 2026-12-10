//! CSS `flex` shorthand projection and main-axis bounding checks.
use super::{err, numeric_literal};
use crate::{BindingsRow, FontUse, LowerError, Lowerer, Scope};
use contract_syntax::{Attr, Expr};
use exact_kernel::StyleId;

impl Lowerer<'_> {
    pub(crate) fn bind_flex(
        &mut self,
        a: &Attr,
        scope: &Scope,
        locals: u16,
        font: &[FontUse],
        bindings: &mut Vec<BindingsRow>,
        whole: bool,
    ) -> Result<(), LowerError> {
        let authored_map = crate::theme::authored_literals_in(&a.value);
        let authored_ok = whole && a.written && !a.name.starts_with("::");
        let (mut pending, mut errs) = (Vec::new(), Vec::new());
        for (index, row) in [StyleId::FlexGrow, StyleId::FlexShrink, StyleId::FlexBasis]
            .into_iter()
            .enumerate()
        {
            let value = flex_component(&a.value, index)?;
            let component = Attr { value, ..a.clone() };
            let (code, ty) = self.typed_code(&component.value, scope, locals)?;
            if index < 2 && ty.is_string() {
                return err("lower-attr-type", "a computed `flex` must be a number, a literal CSS shorthand or a choice of literal shorthands; for a computed basis write the longhands, as in `flex-grow=1 flex-shrink=1 flex-basis=w`", a.span);
            }
            super::check_style_all(
                &component,
                &[row],
                &ty,
                font,
                scope,
                &self.types.shapes,
                Some(&authored_map),
                &|s, raw| authored_ok && self.is_authored_literal(s, raw),
                &mut errs,
            );
            pending.push(crate::style_row(row, code, a.written));
        }
        if !errs.is_empty() {
            self.errors
                .extend(crate::theme::reconcile_split_errors(a, errs));
            return Ok(());
        }
        bindings.extend(pending);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bind_four_sided(
        &mut self,
        a: &Attr,
        rows: &[StyleId],
        scope: &Scope,
        locals: u16,
        font: &[FontUse],
        bindings: &mut Vec<BindingsRow>,
        authored_ok: bool,
    ) -> Result<bool, LowerError> {
        crate::shorthands::computed_list(self, scope, &a.name, &a.value)?;
        let Some(sides) = crate::shorthands::sides(&a.name, &a.value)? else {
            return Ok(false);
        };
        let authored_map = crate::theme::authored_literals_in(&a.value);
        let (mut pending, mut errs) = (Vec::new(), Vec::new());
        for (&row, value) in rows.iter().zip(sides) {
            let (code, ty) = self.typed_code(&value, scope, locals)?;
            let side = Attr { value, ..a.clone() };
            super::check_style_all(
                &side,
                &[row],
                &ty,
                font,
                scope,
                &self.types.shapes,
                Some(&authored_map),
                &|s, raw| authored_ok && self.is_authored_literal(s, raw),
                &mut errs,
            );
            pending.push(crate::style_row(row, code, a.written));
        }
        if !errs.is_empty() {
            self.errors
                .extend(crate::theme::reconcile_split_errors(a, errs));
            return Ok(true);
        }
        bindings.extend(pending);
        Ok(true)
    }
}

/// CSS flex shorthand, projected into the three longhands before bytecode.
pub(crate) fn flex_component(value: &Expr, index: usize) -> Result<Expr, LowerError> {
    let mut out = value.clone();
    match &mut out {
        Expr::None(_) => {}
        Expr::Ternary(_, yes, no, _) => {
            **yes = flex_component(yes, index)?;
            **no = flex_component(no, index)?;
        }
        Expr::Match { some, none, .. } => {
            **some = flex_component(some, index)?;
            **none = flex_component(none, index)?;
        }
        Expr::Let { body, .. } => **body = flex_component(body, index)?,
        Expr::Typed(inner, ..) => out = flex_component(inner, index)?,
        Expr::Str(text, span) => {
            let number = |s: &str| exact_kernel::style::parse_css_number(s).filter(|n| *n >= 0.0);
            let (grow, shrink, basis) = match text.trim() {
                word if word.eq_ignore_ascii_case("none") => (0.0, 0.0, "auto"),
                word if word.eq_ignore_ascii_case("auto") => (1.0, 1.0, "auto"),
                word if word.eq_ignore_ascii_case("initial")
                    || word.eq_ignore_ascii_case("unset") =>
                {
                    (0.0, 1.0, "auto")
                }
                text => {
                    let mut depth = 0;
                    let words: Vec<_> = text
                        .split(|c: char| {
                            if c == '(' {
                                depth += 1;
                            }
                            if c == ')' {
                                depth -= 1;
                            }
                            c.is_ascii_whitespace() && depth == 0
                        })
                        .filter(|s| !s.is_empty())
                        .collect();
                    let mut factors = Vec::new();
                    let mut factor_positions = Vec::new();
                    let mut basis = None;
                    for (position, word) in words.into_iter().enumerate() {
                        if let Some(n) = number(word) {
                            factors.push(n);
                            factor_positions.push(position);
                        } else if basis.replace(word).is_some() {
                            return err(
                                "lower-attr-value",
                                "`flex` expects none, auto, or <grow> [<shrink>] [<basis>]",
                                *span,
                            );
                        }
                    }
                    // A third unitless zero is a zero length, not a factor.
                    if factors.len() == 3 && factors[2] == 0.0 && basis.is_none() {
                        factors.pop();
                        factor_positions.pop();
                        basis = Some("0");
                    }
                    if factors.len() > 2
                        || (factors.is_empty() && basis.is_none())
                        || depth != 0
                        || (factor_positions.len() == 2
                            && factor_positions[1] != factor_positions[0] + 1)
                    {
                        return err(
                            "lower-attr-value",
                            "`flex` expects none, auto, or <grow> [<shrink>] [<basis>]",
                            *span,
                        );
                    }
                    (
                        factors.first().copied().unwrap_or(1.0),
                        factors.get(1).copied().unwrap_or(1.0),
                        basis.unwrap_or("0%"),
                    )
                }
            };
            out = match index {
                0 => Expr::Number(grow, *span),
                1 => Expr::Number(shrink, *span),
                _ => Expr::Str(basis.into(), *span),
            };
        }
        _ if index == 1 => out = Expr::Number(1.0, value.span()),
        _ if index == 2 => out = Expr::Str("0%".into(), value.span()),
        _ => {}
    }
    Ok(out)
}

/// A literal `flex` (a number or the CSS shorthand's text) as its three
/// longhands; `None` for a computed one, which the bake's measured-layout
/// lint judges.
pub(crate) fn flex_longhands(value: &Expr) -> Option<(f64, f64, String)> {
    if !matches!(crate::routes::untyped(value), Expr::Str(..)) && numeric_literal(value).is_none() {
        return None;
    }
    let part = |i| flex_component(value, i).ok();
    let grow = part(0).as_ref().and_then(numeric_literal)?;
    let shrink = part(1).as_ref().and_then(numeric_literal)?;
    let Some(Expr::Str(basis, _)) = part(2) else {
        return None;
    };
    Some((grow, shrink, basis))
}

/// Whether a `flex` bounds its box on the main axis by itself: a positive
/// grow (it takes the container's free space), or a definite length basis,
/// zero included (`flex="0 0 0px"` is an empty scrollport, as `height=0`
/// is). `none`, `initial`, `unset`, `"0"` (grow 0 over a `0%` basis) and
/// zero grow over `auto`, content or a zero percentage are not. A computed
/// value is left to the bake's lint.
pub(crate) fn flex_bounds(value: &Expr) -> bool {
    let Some((grow, _, basis)) = flex_longhands(value) else {
        return true;
    };
    grow > 0.0 || flex_basis_bounds(&basis)
}

/// Whether a literal flex basis is a definite length: not `auto`, a content
/// keyword or a zero percentage.
pub(crate) fn flex_basis_bounds(basis: &str) -> bool {
    let basis = basis.trim();
    let intrinsic = matches!(
        basis,
        "auto" | "content" | "min-content" | "max-content" | "fit-content"
    );
    let zero_percent = basis
        .strip_suffix('%')
        .is_some_and(|n| n.trim().parse::<f64>().is_ok_and(|n| n == 0.0));
    !(intrinsic || zero_percent)
}
