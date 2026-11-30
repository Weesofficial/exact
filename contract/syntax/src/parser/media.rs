//! Authored width media query blocks (`@media (min-width: 900px)`, LLP 1048.003 D3):
//! indented blocks of literal CSS style rows inside a `style` declaration or under a view node.

use super::*;
use crate::media::{media_attr, WidthBound, WidthQuery};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CmpOp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
}

impl Parser {
    /// Whether the line starts a width media block (`@media`).
    pub(super) fn at_media(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Punct("@media"))
    }

    /// Parse `@media <query>` and its indented block of literal style rows, adding them to `attrs`.
    pub(super) fn media_part(&mut self, owner: &str, attrs: &mut Vec<Attr>) -> R<()> {
        let start = self.next().span;
        let query = self.media_query(start)?;
        let end = self.tokens[self.pos.saturating_sub(1)].span;
        let span = Span {
            end_col: end.end_col,
            ..start
        };
        let canonical = query.to_css();
        let prefix = format!("@media {canonical} ");
        if attrs.iter().any(|a| a.name.starts_with(&prefix)) {
            return Err(SyntaxError {
                id: "syntax-media",
                message: format!(
                    "a second `@media {canonical}` in {owner}: write its rows in one block"
                ),
                span,
            });
        }
        if matches!(self.peek_kind(), TokenKind::Punct("{")) {
            return self.err(
                "syntax-media",
                "`@media` uses an indented block in Contract, not `{ ... }`: indent its `attr=literal` rows on the lines below",
            );
        }
        self.newline()?;
        let within = format!("{owner} @media {canonical}");
        let mut declared = Vec::new();
        self.block(|p| {
            if p.at_media()
                || p.at_state()
                || p.at_part()
                || (matches!(p.peek_kind(), TokenKind::Ident(_)) && !p.at_continuation())
            {
                return p.err(
                    "syntax-media",
                    "`@media` holds `attr=literal` style rows only, never nested blocks or child elements",
                );
            }
            declared.extend(p.literal_line(&within)?);
            Ok(())
        })?;
        if declared.is_empty() {
            return Err(SyntaxError {
                id: "syntax-empty-block",
                message: format!(
                    "`@media {canonical}` needs its style rows indented under it: `flex-direction=\"row\"`"
                ),
                span,
            });
        }
        for a in declared {
            let name = media_attr(&canonical, &a.name);
            if attrs.iter().any(|b| b.name == name) {
                return Err(SyntaxError {
                    id: "syntax-duplicate-attr",
                    message: format!(
                        "`{}` appears twice in `@media {canonical}` of {owner}",
                        a.name
                    ),
                    span: a.span,
                });
            }
            attrs.push(Attr { name, ..a });
        }
        Ok(())
    }

    fn media_query(&mut self, start: Span) -> R<WidthQuery> {
        let mut q = WidthQuery {
            min: None,
            max: None,
        };
        if matches!(self.peek_kind(), TokenKind::Ident(w) if w == "not" || w == "only" || w == "screen" || w == "print" || w == "all")
        {
            let w = match self.peek_kind() {
                TokenKind::Ident(w) => w.clone(),
                _ => unreachable!(),
            };
            return self.err(
                "syntax-media",
                format!(
                    "`@media {w}` is not supported: `@media` takes width clauses in parentheses, such as `@media (min-width: 900px)` or `@media (width >= 900px)`"
                ),
            );
        }
        self.media_clause(&mut q)?;
        loop {
            match self.peek_kind() {
                TokenKind::Ident(w) if w == "and" => {
                    self.next();
                    self.media_clause(&mut q)?;
                }
                TokenKind::Ident(w) if w == "or" => {
                    return self.err(
                        "syntax-media",
                        "`or` is not supported in `@media`; write separate `@media` blocks instead",
                    );
                }
                TokenKind::Punct(",") => {
                    return self.err(
                        "syntax-media",
                        "comma-separated `@media` lists are not supported; write separate `@media` blocks instead",
                    );
                }
                _ => break,
            }
        }
        if !q.is_valid() {
            return Err(SyntaxError {
                id: "syntax-media",
                message: "`@media` width bounds are contradictory and can never match".into(),
                span: start,
            });
        }
        Ok(q)
    }

    fn media_clause(&mut self, q: &mut WidthQuery) -> R<()> {
        if !self.at_punct("(") {
            return self.err(
                "syntax-media",
                format!(
                    "expected a width clause like `(min-width: 900px)` or `(width >= 900px)`, found {}",
                    describe(self.peek_kind())
                ),
            );
        }
        self.next();
        match self.peek_kind().clone() {
            TokenKind::Ident(name) => {
                let name_span = self.next().span;
                match name.as_str() {
                    "min-width" | "max-width" => {
                        if !self.at_punct(":") {
                            return self.err(
                                "syntax-media",
                                format!("expected `:` after `{name}`, as `({name}: 900px)`"),
                            );
                        }
                        self.next();
                        let px = self.media_px()?;
                        let bound = WidthBound {
                            px,
                            inclusive: true,
                        };
                        if name == "min-width" {
                            q.tighten_min(bound);
                        } else {
                            q.tighten_max(bound);
                        }
                    }
                    "width" => {
                        if self.at_punct(":") {
                            self.next();
                            let px = self.media_px()?;
                            q.tighten_min(WidthBound {
                                px,
                                inclusive: true,
                            });
                            q.tighten_max(WidthBound {
                                px,
                                inclusive: true,
                            });
                        } else if let Some(op) = self.media_cmp_op() {
                            let px = self.media_px()?;
                            apply_width_cmp(q, op, px);
                        } else {
                            return self.err(
                                "syntax-media",
                                "expected `:`, `<`, `<=`, `>`, `>=`, or `=` after `width`, as `(width >= 900px)`",
                            );
                        }
                    }
                    "prefers-color-scheme" => {
                        return Err(SyntaxError {
                            id: "syntax-media",
                            message: "`@media (prefers-color-scheme: ...)` is not supported: use `light-dark(light, dark)` or `theme` tokens instead".into(),
                            span: name_span,
                        });
                    }
                    "prefers-reduced-motion"
                    | "prefers-contrast"
                    | "prefers-reduced-transparency" => {
                        return Err(SyntaxError {
                            id: "syntax-media",
                            message: format!(
                                "`@media ({name}: ...)` is not supported: read `exactViewport()` for preference-driven behavior"
                            ),
                            span: name_span,
                        });
                    }
                    _ => {
                        return Err(SyntaxError {
                            id: "syntax-media",
                            message: format!(
                                "`{name}` is not a supported `@media` feature: `@media` supports viewport width only (`min-width`, `max-width`, `width`)"
                            ),
                            span: name_span,
                        });
                    }
                }
            }
            TokenKind::Number(_) | TokenKind::Punct("-") => {
                // Range with length on the left: `(600px <= width)` or `(600px <= width < 1200px)`.
                let left = self.media_px()?;
                let Some(op1) = self.media_cmp_op() else {
                    return self.err(
                        "syntax-media",
                        "expected `<`, `<=`, `>`, `>=`, or `=` before `width`, as `(600px <= width < 1200px)`",
                    );
                };
                match self.peek_kind().clone() {
                    TokenKind::Ident(w) if w == "width" => {
                        self.next();
                    }
                    other => {
                        return self.err(
                            "syntax-media",
                            format!(
                                "expected `width` in range media query, found {}",
                                describe(&other)
                            ),
                        );
                    }
                }
                apply_width_cmp(q, flip_cmp(op1), left);
                if let Some(op2) = self.media_cmp_op() {
                    // CSS Media Queries Level 4: chained range operators must point in the same direction.
                    let same_dir = matches!(
                        (op1, op2),
                        (CmpOp::Lt | CmpOp::Le, CmpOp::Lt | CmpOp::Le)
                            | (CmpOp::Gt | CmpOp::Ge, CmpOp::Gt | CmpOp::Ge)
                    );
                    if !same_dir {
                        return self.err(
                            "syntax-media",
                            "chained width range operators must point in the same direction, as `(600px <= width < 1200px)`",
                        );
                    }
                    let right = self.media_px()?;
                    apply_width_cmp(q, op2, right);
                }
            }
            other => {
                return self.err(
                    "syntax-media",
                    format!(
                        "expected `min-width`, `max-width`, or `width` inside `@media (...)`, found {}",
                        describe(&other)
                    ),
                );
            }
        }
        if !self.at_punct(")") {
            return self.err(
                "syntax-media",
                format!(
                    "expected `)` to close `@media` clause, found {}",
                    describe(self.peek_kind())
                ),
            );
        }
        self.next();
        Ok(())
    }

    fn media_cmp_op(&mut self) -> Option<CmpOp> {
        let op = match self.peek_kind() {
            TokenKind::Punct("<") => CmpOp::Lt,
            TokenKind::Punct("<=") => CmpOp::Le,
            TokenKind::Punct(">") => CmpOp::Gt,
            TokenKind::Punct(">=") => CmpOp::Ge,
            TokenKind::Punct("=") => CmpOp::Eq,
            _ => return None,
        };
        self.next();
        Some(op)
    }

    fn media_px(&mut self) -> R<f64> {
        if self.at_punct("-") {
            return self.err(
                "syntax-media",
                "`@media` width thresholds must be non-negative `px` lengths",
            );
        }
        let tok = self.peek().clone();
        let TokenKind::Number(n) = tok.kind else {
            return self.err(
                "syntax-media",
                format!(
                    "expected a `px` width length like `900px`, found {}",
                    describe(&tok.kind)
                ),
            );
        };
        self.next();
        if !n.is_finite() || n < 0.0 {
            return Err(SyntaxError {
                id: "syntax-media",
                message: "`@media` width thresholds must be non-negative `px` lengths".into(),
                span: tok.span,
            });
        }
        match self.peek_kind() {
            TokenKind::Ident(u) if u == "px" => {
                self.next();
                Ok(n)
            }
            TokenKind::Ident(u) => {
                let u = u.clone();
                self.err(
                    "syntax-media",
                    format!(
                        "`{u}` is not supported in `@media`: width media queries take `px` lengths, such as `@media (min-width: 900px)`"
                    ),
                )
            }
            TokenKind::Punct("%") => self.err(
                "syntax-media",
                "`%` is not supported in `@media`: width media queries take `px` lengths, such as `@media (min-width: 900px)`",
            ),
            _ if n == 0.0 => Ok(0.0),
            _ => self.err(
                "syntax-media",
                format!(
                    "expected `px` after `{n}` in `@media`, such as `@media (min-width: {n}px)`"
                ),
            ),
        }
    }
}

fn flip_cmp(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        CmpOp::Eq => CmpOp::Eq,
    }
}

fn apply_width_cmp(q: &mut WidthQuery, op: CmpOp, px: f64) {
    match op {
        CmpOp::Gt => q.tighten_min(WidthBound {
            px,
            inclusive: false,
        }),
        CmpOp::Ge => q.tighten_min(WidthBound {
            px,
            inclusive: true,
        }),
        CmpOp::Lt => q.tighten_max(WidthBound {
            px,
            inclusive: false,
        }),
        CmpOp::Le => q.tighten_max(WidthBound {
            px,
            inclusive: true,
        }),
        CmpOp::Eq => {
            q.tighten_min(WidthBound {
                px,
                inclusive: true,
            });
            q.tighten_max(WidthBound {
                px,
                inclusive: true,
            });
        }
    }
}
