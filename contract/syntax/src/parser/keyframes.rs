//! `keyframes Name`: CSS `@keyframes` in Contract's indented form
//! (LLP 1055 D5). Each line is one or more selectors — `from`, `to`, or a
//! percentage, separated by commas — then `attr=literal` values.

use super::*;

impl Parser<'_> {
    pub(super) fn keyframes_decl(&mut self) -> R<KeyframesDecl> {
        let span = self.expect_word("keyframes")?;
        let name = self.named_ident(span)?;
        self.eat_block_colon_newline()?;
        let frames = self.required_block(span, "keyframes", |p| {
            let line = p.peek().span;
            let mut selectors = Vec::new();
            loop {
                let token = p.next();
                let end = token.span.end_col;
                let offset = match token.kind {
                    // In any ASCII case, as CSS reads a keyword (CSS Values 4 §6.1).
                    TokenKind::Ident(w) if w.eq_ignore_ascii_case("from") => 0.0,
                    TokenKind::Ident(w) if w.eq_ignore_ascii_case("to") => 100.0,
                    // `%` follows its number with no space, as in CSS.
                    TokenKind::Number(n) if p.peek().span.col == end && p.eat_punct("%") => n,
                    TokenKind::Indent => {
                        return Err(SyntaxError {
                            id: "syntax-keyframe-selector",
                            message: "a keyframe is one line, its selector then its values: `50% opacity=0.5 rotate=\"-2deg\"`".into(),
                            span: token.span,
                        })
                    }
                    other => {
                        return Err(SyntaxError {
                            id: "syntax-keyframe-selector",
                            message: format!(
                                "a keyframe starts with `from`, `to` or a percentage (`50%`), found {}",
                                describe(&other)
                            ),
                            span: token.span,
                        })
                    }
                };
                if !(0.0..=100.0).contains(&offset) {
                    return Err(SyntaxError {
                        id: "syntax-keyframe-selector",
                        message: format!("a keyframe selector is between 0% and 100%, not {offset}%"),
                        span: token.span,
                    });
                }
                selectors.push(offset);
                if !p.eat_punct(",") {
                    break;
                }
            }
            let mut attrs = Vec::new();
            while !matches!(p.peek_kind(), TokenKind::Newline | TokenKind::Eof | TokenKind::Dedent) {
                let (aname, aspan) = match (p.peek_kind().clone(), p.peek2().clone()) {
                    (TokenKind::Ident(n), TokenKind::Punct("=")) => (n, p.next().span),
                    (other, _) => {
                        return p.err(
                            "syntax-expected-attr",
                            format!("expected `property=literal` in a keyframe, found {}", describe(&other)),
                        )
                    }
                };
                p.next();
                let value = p.attr_value()?;
                let value = p.apply_physical_unit(value)?;
                // Unknown units still refuse as unquoted lengths.
                p.unquoted_unit(&aname, &value)?;
                // A palette function (`color=accent()`, `color=tone("strong",
                // 0.4)`) is constant too: lowering folds it to its literal
                // from its arguments (LLP 1062 D9).
                if !matches!(value, Expr::Number(..) | Expr::Str(..) | Expr::Call(..)) {
                    return Err(SyntaxError {
                        id: "contract-keyframe-literal",
                        message: format!("`{aname}` in `keyframes {name}` must be a literal or a function of literals: keyframes are constant"),
                        span: aspan,
                    });
                }
                if attrs.iter().any(|a: &Attr| a.name == aname) {
                    return Err(SyntaxError {
                        id: "syntax-duplicate-attr",
                        message: format!("attribute `{aname}` appears twice in one keyframe"),
                        span: aspan,
                    });
                }
                attrs.push(Attr {
                    name: aname,
                    value,
                    span: aspan,
                    written: true,
                });
            }
            p.newline()?;
            Ok(KeyframeDecl {
                selectors,
                attrs,
                span: line,
            })
        })?;
        Ok(KeyframesDecl { name, frames, span })
    }
}
