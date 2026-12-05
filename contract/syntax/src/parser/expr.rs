//! Expressions: precedence climbing over binary operators, prefix
//! operators, postfix field access, and primaries (literals, templates,
//! calls, `some`, inline `match`), with the depth each node is built at.

use super::*;
use std::sync::Arc;

/// How deeply expressions may nest in the source (parentheses, prefix
/// operators, arguments, branches), and how deep one expression's tree may
/// be (a long `+` chain is a deep tree). Every later pass recurses over the
/// tree; these bounds keep a compile inside a 2 MB thread's stack even
/// unoptimized (a release build has room for ten times as much), and past
/// them is a refusal, never a stack overflow. No app's deepest expression
/// is a third of either (21 levels, 2026-09-22).
const MAX_NESTING: u32 = 64;
const MAX_TREE_DEPTH: usize = 100;

impl Parser {
    pub(super) fn state_literal(&mut self) -> R<Expr> {
        // Stop before a binary operator: `in 0 -2 2` is three literals.
        let mut value = self.unary()?;
        check_state_literal(&mut value)?;
        Ok(value)
    }

    pub(super) fn expr(&mut self) -> R<Expr> {
        self.nest()?;
        let e = self.ternary();
        self.depth -= 1;
        e
    }

    /// Record the depth of a node just built over children `below` deep,
    /// refusing it past the bound before anything deeper exists.
    pub(super) fn built(&mut self, below: usize, span: Span) -> R<()> {
        self.last = below + 1;
        if self.last > MAX_TREE_DEPTH {
            return Err(SyntaxError {
                id: "syntax-expression-depth",
                message: format!(
                    "this expression is more than {MAX_TREE_DEPTH} operations deep: split it into `derive`s"
                ),
                span,
            });
        }
        Ok(())
    }

    pub(super) fn nest(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            self.depth -= 1;
            return self.err(
                "syntax-expression-depth",
                format!("expressions nest more than {MAX_NESTING} deep here: name the inner ones with `derive`"),
            );
        }
        Ok(())
    }

    pub(super) fn ternary(&mut self) -> R<Expr> {
        let cond = self.binary(0)?;
        if self.eat_punct("?") {
            // `x ?? d`, `x?.f`: TypeScript's absence, which Contract spells as an option.
            let (mark, next) = (self.tokens[self.pos - 1].span, self.peek().span);
            let touching = next.line == mark.line && next.col == mark.end_col;
            if touching && (self.at_punct("?") || self.at_punct(".")) {
                let form = if self.at_punct("?") { "??" } else { "?." };
                return self.err(
                    "syntax-refused-idiom",
                    format!("Contract has no `{form}`: absence is an option, so `x ?? d` is `match x {{ case some(v) => v, case none => d }}` and `x?.f` is `match x {{ case some(v) => some(v.f), case none => none }}`"),
                );
            }
            let below = self.last;
            let a = self.expr()?;
            let below = below.max(self.last);
            // A ternary broken over lines outside brackets (authoring bench): the
            // next line starts with its `:`.
            let next = self.tokens[self.pos..]
                .iter()
                .find(|t| !matches!(t.kind, TokenKind::Newline | TokenKind::Indent));
            if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Indent)
                && matches!(next.map(|t| &t.kind), Some(TokenKind::Punct(":")))
            {
                return self.err(
                    "syntax-expected",
                    "the ternary's `:` is on the next line, and a line ends an expression \
                     outside brackets: wrap the whole ternary in parentheses, as in \
                     `let label = (done\n      ? \"Done\"\n      : \"Open\")`",
                );
            }
            self.expect_punct(":")?;
            let b = self.expr()?;
            let span = cond.span();
            self.built(below.max(self.last), span)?;
            return Ok(Expr::Ternary(
                Box::new(cond),
                Box::new(a),
                Box::new(b),
                span,
            ));
        }
        Ok(cond)
    }

    pub(super) fn binary(&mut self, min_prec: u8) -> R<Expr> {
        let mut left = self.unary()?;
        let mut depth = self.last;
        loop {
            let (op, prec) = match self.peek_kind() {
                TokenKind::Punct("||") => (BinOp::Or, 1),
                TokenKind::Ident(w) if w == "or" => (BinOp::Or, 1),
                TokenKind::Punct("&&") => (BinOp::And, 2),
                TokenKind::Ident(w) if w == "and" => (BinOp::And, 2),
                TokenKind::Punct("==") => (BinOp::Eq, 3),
                TokenKind::Punct("!=") => (BinOp::Ne, 3),
                TokenKind::Punct("<") => (BinOp::Lt, 4),
                TokenKind::Punct("<=") => (BinOp::Le, 4),
                TokenKind::Punct(">") => (BinOp::Gt, 4),
                TokenKind::Punct(">=") => (BinOp::Ge, 4),
                TokenKind::Punct("+") => (BinOp::Add, 5),
                TokenKind::Punct("-") => (BinOp::Sub, 5),
                TokenKind::Punct("*") => (BinOp::Mul, 6),
                TokenKind::Punct("/") => (BinOp::Div, 6),
                TokenKind::Punct("%") => (BinOp::Rem, 6),
                _ => break,
            };
            if prec < min_prec {
                break;
            }
            self.next();
            // `a === b`: `==` then `=`.
            if matches!(op, BinOp::Eq | BinOp::Ne) && self.at_punct("=") {
                let strict = if op == BinOp::Eq { "===" } else { "!==" };
                let loose = if op == BinOp::Eq { "==" } else { "!=" };
                return self.err(
                    "syntax-refused-idiom",
                    format!("Contract has no `{strict}`: write `{loose}`, which compares lists and records by value"),
                );
            }
            let right = self.binary(prec + 1)?;
            let span = left.span();
            self.built(depth.max(self.last), span)?;
            depth = self.last;
            left = Expr::Binary(op, left.into(), right.into(), span);
        }
        self.last = depth;
        Ok(left)
    }

    pub(super) fn unary(&mut self) -> R<Expr> {
        self.refuse_update_operator()?;
        let op = if self.at_punct("-") {
            UnOp::Neg
        } else if self.at_punct("!") || self.at_ident("not") {
            UnOp::Not
        } else {
            return self.postfix();
        };
        let span = self.next().span;
        self.nest()?;
        let e = self.unary();
        self.depth -= 1;
        let e = e?;
        self.built(self.last, span)?;
        Ok(Expr::Unary(op, Box::new(e), span))
    }

    pub(super) fn postfix(&mut self) -> R<Expr> {
        let mut e = self.primary()?;
        loop {
            let (last, next) = (self.tokens[self.pos - 1].span, self.peek().span);
            if next.line == last.line {
                self.refuse_update_operator()?;
            }
            // `xs[i]`, `s[0]`: the web's bracket indexing, directly after its value.
            if self.at_punct("[") && next.line == last.line && next.col == last.end_col {
                return self.err(
                    "syntax-refused-idiom",
                    "Contract has no `xs[i]`: write `xs.at(i)`, an option (`none` past the end; a negative index counts from the end, unlike `xs[i]`), read as `match xs.at(i) { case some(x) => x, case none => 0 }` with what `none` shows; for text, `s.slice(i, i + 1)`",
                );
            }
            if !self.at_punct(".") {
                break;
            }
            self.next();
            let (field, span) = self.field_name()?;
            // `xs.map(f)`: the web's method call, directly after the name.
            let next = self.peek().span;
            if self.at_punct("(")
                && next.line == span.line
                && next.col == span.col + field.chars().count() as u32
            {
                // @ref LLP 1116.015 D2 — a roster function whose first argument is
                // its subject is called on it: `s.trim()` is `trim(s)`.
                if crate::idioms::is_method(&field) {
                    let below = self.last;
                    self.next();
                    let mut args = vec![e];
                    args.extend(self.call_args()?);
                    self.built(below.max(self.last), span)?;
                    self.methods.push((field.clone(), span, self.in_block));
                    e = Expr::Call(field, args, span);
                    continue;
                }
                return Err(SyntaxError {
                    id: "syntax-method-call",
                    message: format!(
                        "`.{field}(…)` is a method call: {}",
                        crate::idioms::method_fix(&field)
                    ),
                    span,
                });
            }
            self.built(self.last, span)?;
            // `xs.length` is `length(xs)`, which the checker resolves by the
            // receiver's type: a record's `length` field is read as one
            // (@ref LLP 1116.015 D2, amended 2026-10-17).
            e = if field == "length" {
                self.methods.push((field.clone(), span, self.in_block));
                Expr::Call(field, vec![e], span)
            } else {
                Expr::Member(Arc::new(e), field, span)
            };
        }
        Ok(e)
    }

    // Only expression positions distinguish updates from CSS's dashed names.
    // Keep the signs separate in the lexer for `color-profile --brand`.
    fn refuse_update_operator(&self) -> R<()> {
        let first = self.peek();
        let Some(second) = self.tokens.get(self.pos + 1) else {
            return Ok(());
        };
        if let (TokenKind::Punct(sign @ ("-" | "+")), TokenKind::Punct(other)) =
            (&first.kind, &second.kind)
        {
            if sign == other
                && first.span.line == second.span.line
                && first.span.end_col == second.span.col
            {
                return self.err(
                    "syntax-refused-idiom",
                    format!("Contract has no `{sign}{sign}`: write `n {sign} 1`, or `n = n {sign} 1` in an action; for double negation write `-(-n)` or `- -n`"),
                );
            }
        }
        Ok(())
    }

    pub(super) fn primary(&mut self) -> R<Expr> {
        let t = self.next();
        let span = t.span;
        // A leaf's depth; a composite records its own below.
        self.last = 1;
        match t.kind {
            TokenKind::Number(n) => Ok(Expr::Number(n, span)),
            TokenKind::Str(s) => Ok(Expr::Str(s, span)),
            TokenKind::Template(raw) => self.template(&raw, span),
            TokenKind::Punct("(") => {
                let e = self.expr()?;
                self.expect_punct(")")?;
                Ok(e)
            }
            // `[a, b]`, `[]` (LLP 1088 §9.1). Items may span lines (the
            // lexer counts bracket depth), and a trailing comma is kept, as
            // in JavaScript.
            TokenKind::Punct("[") => {
                let (mut items, mut deepest) = (Vec::new(), 0);
                while !self.at_punct("]") {
                    // `[...xs, x]`: the web's spread.
                    if self.at_punct(".") {
                        return self.err(
                            "syntax-refused-idiom",
                            "Contract has no spread: write `xs.concat([x])` for `[...xs, x]`",
                        );
                    }
                    items.push(self.expr()?);
                    deepest = deepest.max(self.last);
                    if !self.eat_punct(",") {
                        break;
                    }
                }
                if !self.eat_punct("]") {
                    return self.err(
                        "syntax-expected",
                        format!(
                            "expected `,` or `]` in a list, found {}",
                            describe(self.peek_kind())
                        ),
                    );
                }
                self.built(deepest, span)?;
                Ok(Expr::List(items, span))
            }
            // `none(value=1)`: a reserved word names no shape (LLP 1088 D5).
            TokenKind::Ident(w)
                if matches!(w.as_str(), "true" | "false" | "none") && self.at_punct("(") =>
            {
                Err(SyntaxError {
                    id: "syntax-keyword-as-value",
                    message: format!(
                        "{}, so it names no shape or function",
                        super::names::reserved_message(&w).replace("; choose another name", "")
                    ),
                    span,
                })
            }
            TokenKind::Ident(w) => match w.as_str() {
                "true" => Ok(Expr::Bool(true, span)),
                "false" => Ok(Expr::Bool(false, span)),
                "none" => Ok(Expr::None(span)),
                "some" => {
                    self.expect_punct("(")?;
                    let e = self.expr()?;
                    // `some(xs, x => …)`: the web's `Array.prototype.some`.
                    if self.at_punct(",") {
                        return self.err(
                            "syntax-refused-idiom",
                            format!(
                                "`some(x)` makes an option; {}",
                                crate::idioms::refusal("some").expect("refused")
                            ),
                        );
                    }
                    self.expect_punct(")")?;
                    self.built(self.last, span)?;
                    Ok(Expr::Some(Box::new(e), span))
                }
                "match" => {
                    let subject = self.expr()?;
                    let below = self.last;
                    self.expect_punct("{")?;
                    if self.at_value_case() {
                        return self.value_match(subject, below, span);
                    }
                    self.expect_word("case")?;
                    self.case_word("some")?;
                    self.expect_punct("(")?;
                    let var = self.named_ident(span)?;
                    self.expect_punct(")")?;
                    self.expect_punct("=>")?;
                    let some = self.expr()?;
                    let below = below.max(self.last);
                    self.expect_punct(",")?;
                    self.expect_word("case")?;
                    self.case_word("none")?;
                    self.expect_punct("=>")?;
                    let none = self.expr()?;
                    self.built(below.max(self.last), span)?;
                    self.eat_punct(",");
                    self.expect_punct("}")?;
                    Ok(Expr::Match {
                        subject: Box::new(subject),
                        var,
                        some: Box::new(some),
                        none: Box::new(none),
                        span,
                    })
                }
                // A contextual keyword (`state`, `key`, `refresh`) reads as the
                // name it is here; a reserved one is never a value (LLP 1088 D5).
                _ if super::names::is_reserved(&w) => Err(SyntaxError {
                    id: "syntax-keyword-as-value",
                    message: format!(
                        "`{w}` is reserved in Contract (it shapes an expression), so it is not a value"
                    ),
                    span,
                }),
                _ => {
                    if self.eat_punct("(") {
                        let start = self.pos - 2;
                        let args = self.call_args()?;
                        if (crate::idioms::is_method(&w) || w == "length") && !args.is_empty() {
                            let message = crate::idioms::method_form(&w, &args);
                            let edits = self.method_edits(start, &w, args.len());
                            self.free.push((w.clone(), SyntaxError { id: "syntax-method-form", message, span }, edits, self.in_block));
                        }
                        self.built(self.last, span)?;
                        Ok(Expr::Call(w, args, span))
                    } else {
                        Ok(Expr::Ident(w, span))
                    }
                }
            },
            other => {
                // `press={() => add()}`: a JSX handler.
                let hint = if matches!(other, TokenKind::Punct("{")) {
                    "; Contract has no `{…}`: a handler names an action (`press=add`, `press=add(item)`) and a value is written directly (`width=10`)"
                } else if matches!(other, TokenKind::Newline)
                    && self.pos.checked_sub(2).is_some_and(|i| matches!(&self.tokens[i].kind, TokenKind::Punct(p) if *p != "="))
                {
                    // `n > 1 ?` with the rest on the next line; a value missing after `=` is not told to wrap.
                    "; an expression continues on the next line only inside parentheses: wrap the whole expression in parentheses, as in `derive label = (done ?\n    \"Done\" : \"Open\")`"
                } else {
                    ""
                };
                Err(SyntaxError {
                    id: "syntax-expected-expression",
                    message: format!("expected an expression, found {}{hint}", describe(&other)),
                    span,
                })
            }
        }
    }

    /// Whether an arrow function starts here: `x =>`, `() =>`, `(x) =>` or
    /// `(x, i) =>` (LLP 1017.003 D1).
    pub(super) fn arrow_ahead(&self) -> bool {
        let at = |k: usize| &self.tokens[(self.pos + k).min(self.tokens.len() - 1)].kind;
        let name = |k: usize| matches!(at(k), TokenKind::Ident(_));
        let punct = |k: usize, p: &str| matches!(at(k), TokenKind::Punct(q) if *q == p);
        if name(0) {
            return punct(1, "=>");
        }
        if !punct(0, "(") {
            return false;
        }
        let mut k = 1;
        if name(k) {
            k += 1;
            while punct(k, ",") && name(k + 1) {
                k += 2;
            }
        }
        punct(k, ")") && punct(k + 1, "=>")
    }

    /// An arrow function: its parameters, `=>`, and one expression.
    pub(super) fn arrow(&mut self) -> R<Expr> {
        let span = self.peek().span;
        let mut params = Vec::new();
        if self.eat_punct("(") {
            while !self.at_punct(")") {
                params.push(self.ident()?.0);
                if !self.eat_punct(",") {
                    break;
                }
            }
            self.expect_punct(")")?;
        } else {
            params.push(self.ident()?.0);
        }
        self.expect_punct("=>")?;
        let body = self.expr()?;
        // `x => text x.name`: a view node where a value goes.
        if matches!(body, Expr::Ident(..)) && !self.at_punct(",") && !self.at_punct(")") {
            return Err(SyntaxError {
                id: "syntax-callback-view",
                message: "a callback returns one value, not a view node: repeat children with `for x in xs key=x.id` under their parent".into(),
                span: body.span(),
            });
        }
        self.built(self.last, span)?;
        Ok(Expr::Arrow {
            params,
            body: Box::new(body),
            span,
        })
    }

    pub(super) fn template(&mut self, raw: &str, span: Span) -> R<Expr> {
        let (mut parts, mut deepest) = (Vec::new(), 0);
        let mut text = String::new();
        let mut pos = 0;
        // Text decodes the escapes a `"…"` string does; `\${` is literal text.
        while let Some(c) = raw[pos..].chars().next() {
            if c == '\\' {
                let (decoded, len) = escape(&raw[pos + 1..]).map_err(|message| SyntaxError {
                    id: "syntax-bad-escape",
                    message,
                    span: Span {
                        source_id: span.source_id,
                        ..Span::point(span.line, span.col + 1 + pos as u32)
                    },
                })?;
                text.push(decoded);
                pos += 1 + len;
                continue;
            }
            if !raw[pos..].starts_with("${") {
                text.push(c);
                pos += c.len_utf8();
                continue;
            }
            let after = &raw[pos + 2..];
            let end = template_expr_end(after).ok_or(SyntaxError {
                id: "syntax-unterminated-template-expr",
                message: "`${` never closes`}`".into(),
                span,
            })?;
            if !text.is_empty() {
                parts.push(TemplatePart::Text(std::mem::take(&mut text)));
            }
            let inner = &after[..end];
            // Leading spaces in an expression fragment are not file indentation.
            let leading = inner.len() - inner.trim_start_matches(' ').len();
            let inner = &inner[leading..];
            // `raw` starts after the backtick. Keep byte offsets through Unicode
            // prefixes, repeated interpolations, and recursively nested templates.
            let col = span.col + 1 + (raw.len() - after.len() + leading) as u32;
            let mut tokens = Lexer::tokenize_at(
                inner,
                Span {
                    source_id: span.source_id,
                    ..Span::point(span.line, col)
                },
            )?;
            // `//` starts a comment only outside a string or template, so a
            // fragment the lexer stopped short of its end at one is refused,
            // not read without the text after it.
            let lexed = tokens
                .iter()
                .rev()
                .find(|t| !matches!(t.kind, TokenKind::Newline | TokenKind::Eof))
                .map_or(col, |t| t.span.end_col);
            let rest = &inner[(lexed - col) as usize..];
            if !rest.trim().is_empty() {
                return Err(SyntaxError {
                    id: "syntax-template-expr",
                    message: "`//` in `${…}` is not a comment: a comment starts only outside a string or template".into(),
                    span: Span {
                        source_id: span.source_id,
                        ..Span::point(span.line, lexed + (rest.len() - rest.trim_start().len()) as u32)
                    },
                });
            }
            // A template fragment ends at its closing brace, not the next file
            // line. In particular, `${}` must report that brace's position.
            tokens.last_mut().unwrap().span = Span {
                source_id: span.source_id,
                ..Span::point(span.line, col + inner.len() as u32)
            };
            let mut sub = Parser {
                depth: self.depth,
                view_depth: self.view_depth,
                in_block: self.in_block,
                ..Parser::new(tokens)
            };
            let e = sub.expr()?;
            self.free.append(&mut sub.free);
            self.retired.append(&mut sub.retired);
            self.edits.append(&mut sub.edits);
            self.methods.append(&mut sub.methods);
            deepest = deepest.max(sub.last);
            if !matches!(sub.peek_kind(), TokenKind::Newline | TokenKind::Eof) {
                return sub.err("syntax-template-expr", "unexpected token in `${…}`");
            }
            self.names.names.extend(sub.names.names);
            self.names.sources.extend(sub.names.sources);
            parts.push(TemplatePart::Expr(e));
            pos += 2 + end + 1;
        }
        if !text.is_empty() {
            parts.push(TemplatePart::Text(text));
        }
        self.built(deepest, span)?;
        Ok(Expr::Template(parts, span))
    }
}

fn check_state_literal(value: &mut Expr) -> R<()> {
    match value {
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(..) => Ok(()),
        Expr::Unary(UnOp::Neg, inner, span) if matches!(inner.as_ref(), Expr::Number(..)) => {
            let Expr::Number(n, _) = inner.as_ref() else {
                unreachable!()
            };
            *value = Expr::Number(-n, *span);
            Ok(())
        }
        Expr::Template(parts, span) if parts.iter().all(|p| matches!(p, TemplatePart::Text(_))) => {
            let text = parts
                .iter()
                .map(|p| match p {
                    TemplatePart::Text(text) => text.as_str(),
                    _ => unreachable!(),
                })
                .collect();
            *value = Expr::Str(text, *span);
            Ok(())
        }
        Expr::Some(inner, _) => check_state_literal(inner),
        Expr::List(items, _) => items.iter_mut().try_for_each(check_state_literal),
        Expr::Call(_, fields, _) => {
            let mut names = std::collections::BTreeSet::new();
            for field in fields {
                let Expr::NamedArg(name, value, span) = field else {
                    return Err(state_literal_error(field.span()));
                };
                if !names.insert(name.clone()) {
                    return Err(SyntaxError {
                        id: "syntax-expected-step",
                        message: format!("`expect state`: field `{name}` is given twice"),
                        span: *span,
                    });
                }
                check_state_literal(value)?;
            }
            Ok(())
        }
        _ => Err(state_literal_error(value.span())),
    }
}

fn state_literal_error(span: Span) -> SyntaxError {
    SyntaxError {
        id: "syntax-expected-step",
        message: "`expect state` compares a literal or `state <path>`; literals are numbers, strings, bools, `none`, `some(literal)`, lists, or shapes with literal fields".into(),
        span,
    }
}
