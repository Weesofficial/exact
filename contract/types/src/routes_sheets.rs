use super::*;

pub(super) fn check(row: &contract_syntax::RouteDecl) -> Result<(), TypeError> {
    let has_fallback = || row.fields.iter().any(|f| f.name == "detents");
    for field in &row.fields {
        let name = field.name.as_str();
        if name == "width" && !row.split {
            if !row
                .fields
                .iter()
                .any(|f| f.name == "sizing" && matches!(&f.value, Expr::Str(s, _) if s == "form"))
            {
                return err(
                    "route-split-field",
                    format!(
                        r#"`width` needs a split or a modal with `sizing="form"` (route `{}`)"#,
                        row.name
                    ),
                    field.span,
                );
            }
            if !matches!(field.value, Expr::Number(n, _) if n.is_finite() && n > 0.) {
                return err(
                    "route-sizing",
                    "Use a positive number literal for form `width` or omit it.",
                    field.span,
                );
            }
        }
        let boolean = matches!(
            name,
            "edgeAttached" | "scrollExpands" | "widthFollowsPreferredContentSize"
        );
        if boolean || name == "undimmed" {
            let valid = match &field.value {
                Expr::Bool(_, _) => boolean,
                Expr::Str(stop, _) if !boolean && !stop.is_empty() => {
                    has_fallback()
                        && row
                            .fields
                            .iter()
                            .all(|f| match (f.name.as_str(), &f.value) {
                                ("detents" | ANDROID_DETENTS, Expr::Str(raw, _)) => {
                                    stops(raw).filter(|word| *word == stop).count() == 1
                                }
                                _ => true,
                            })
                }
                _ => false,
            };
            if !valid
                || row.notfound
                || row.split
                || !matches!(
                    row.presentation.as_deref(),
                    Some("modal" | "modal-on-compact")
                )
            {
                let value = if boolean {
                    "a boolean"
                } else {
                    "a stop that occurs exactly once in each declared detent list"
                };
                return err(
                    "route-sheet-options",
                    format!("use {value} for `{name}` on a modal or modal-on-compact route (route `{}`)", row.name),
                    field.span,
                );
            }
        }
        if field.name == "sizing" {
            if row.notfound
                || row.split
                || !matches!(
                    row.presentation.as_deref(),
                    Some("modal" | "modal-on-compact")
                )
                || !matches!(&field.value, Expr::Str(s, _) if matches!(s.as_str(), "form" | "page"))
            {
                return err(
                        "route-sizing",
                        format!("use one `sizing=\"form\"` or `sizing=\"page\"` on a modal or modal-on-compact route (route `{}`)", row.name),
                        field.span,
                    );
            }
        }
        if matches!(name, "detents" | ANDROID_DETENTS) {
            let is_modal = matches!(
                row.presentation.as_deref(),
                Some("modal" | "modal-on-compact" | "inspector")
            );
            if row.notfound || row.split || !is_modal {
                return err(
                    "route-detents",
                    format!(
                        "`{name}=` belongs only on a `modal` or `modal-on-compact` route or an adaptive inspector (route `{}`)",
                        row.name
                    ),
                    field.span,
                );
            }
            if name == ANDROID_DETENTS && !has_fallback() {
                return err(
                    "route-detents",
                    format!(
                        "Add a `detents=` fallback beside `{name}=` on route `{}`",
                        row.name
                    ),
                    field.span,
                );
            }
            let Expr::Str(raw, _) = &field.value else {
                return err(
                    "route-detents",
                    format!(
                        "`{name}=` on route `{}` must be a string literal (e.g. \"medium,large\")",
                        row.name
                    ),
                    field.span,
                );
            };
            let mut words = stops(raw).peekable();
            let valid_detent = |w: &str| {
                matches!(w, "large" | "medium" | "fit-content")
                    || w.parse::<f64>().is_ok_and(|h| h.is_finite() && h > 0.0)
                    || w.strip_suffix('%').is_some_and(|p| {
                        p.parse::<f64>()
                            .is_ok_and(|p| p.is_finite() && p > 0.0 && p <= 100.0)
                    })
            };
            if words.peek().is_none() || !words.all(valid_detent) {
                return err(
                    "route-detents",
                    format!(
                        "Invalid `{name}=\"{raw}\"` on route `{}`. Use `medium`, `large`, `fit-content`, a finite positive height, or a percentage above 0% and at most 100%.",
                        row.name
                    ),
                    field.span,
                );
            }
        }
    }
    Ok(())
}

fn stops(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
}
