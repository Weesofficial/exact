//! Contract vNext declaration & member parsers (LLP 1218.000):
//! local `fragment`, upward `chrome`, relational `query`, grouped `use { ... }`,
//! multi-line `fn` with `let`, `style ... with` / parameterized `style` /
//! `&:hover` / `@media`, `api` groups, `assert ===`, `preview`, and `app uses [...]`.

use super::*;
use crate::ast::vnext::{
    AppCapability, AppDecl, AssertDecl, AssertScenarioDecl, AssertStep, ChromeDecl, FragmentDecl,
    PreviewDecl,
};

impl Parser<'_> {
    /// Parse component-local pure view fragment: `fragment name(a: T, b: U)` + indented or `{ ... }` body.
    pub(super) fn parse_fragment_member(&mut self, comp_name: &str) -> R<()> {
        let fm = self.mark();
        let span = self.expect_word("fragment")?;
        let name = self.named_ident(span)?;
        let mut params = Vec::new();
        if self.eat_punct("(") {
            while !self.at_punct(")") && !matches!(self.peek_kind(), TokenKind::Eof) {
                let (pname, pspan) = self.ident()?;
                let ty = if self.eat_punct(":") {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                params.push(Param {
                    name: pname,
                    ty,
                    span: pspan,
                });
                if !self.eat_punct(",") {
                    break;
                }
            }
            self.expect_punct(")")?;
        }
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `fragment ... { ... }` was retired in Contract Slate v1 (LLP 1248): write `fragment name(...):` with an indented body",
            );
        }
        self.eat_block_colon_newline()?;
        let body = self.view_block()?;
        let key = (comp_name.to_string(), name.clone());
        let vn = self.names.vnext_mut();
        if let Some(first) = vn.fragments.get(&key) {
            return duplicate("fragment", &name, span, first.span);
        }
        vn.fragments.insert(
            key,
            FragmentDecl {
                name,
                params,
                body,
                span,
            },
        );
        self.finish(fm, crate::cst::SyntaxKind::FragmentDecl);
        Ok(())
    }

    /// Parse upward pure `chrome` section inside a component (`LLP 1218.000` D4, `1223.000` D2).
    pub(super) fn parse_chrome_member(&mut self, comp_name: &str) -> R<()> {
        let cm = self.mark();
        let span = self.expect_word("chrome")?;
        let mut chrome = ChromeDecl {
            title: None,
            tab_bar: None,
            bar: None,
            scroll_edge_primary: false,
            span,
        };
        self.block_or_brace(|p| {
            let (key, kspan) = p.ident()?;
            p.expect_punct("=")?;
            match key.as_str() {
                "title" => chrome.title = Some(p.expr()?),
                "tab-bar" => chrome.tab_bar = Some(p.expr()?),
                "bar" => chrome.bar = Some(p.expr()?),
                "scroll-edge" => {
                    let (val, vspan) = p.ident()?;
                    if val != "primary" {
                        return Err(SyntaxError {
                            id: "syntax-chrome-value",
                            message: "`scroll-edge` expects `primary`".into(),
                            span: vspan,
                        });
                    }
                    chrome.scroll_edge_primary = true;
                }
                other => {
                    return Err(SyntaxError {
                        id: "syntax-chrome-field",
                        message: format!(
                            "unknown `chrome` field `{other}`: expected `title`, `tab-bar`, `bar`, or `scroll-edge`"
                        ),
                        span: kspan,
                    });
                }
            }
            p.item_end()?;
            Ok(())
        })?;
        self.finish(cm, crate::cst::SyntaxKind::ChromeBlock);
        self.names
            .vnext_mut()
            .chrome
            .insert(comp_name.to_string(), chrome);
        Ok(())
    }

    /// Parse bounded relational `query name = from x in xs [where pred] [order by key [asc|desc]] [limit N]`.
    /// Lowers directly to a standard pure `derive` `Binding` (0 new Plan opcodes!).
    pub(super) fn parse_query_member(&mut self) -> R<Binding> {
        let qm = self.mark();
        let span = self.expect_word("query")?;
        let name = self.named_ident(span)?;
        self.expect_punct("=")?;
        let mut continued = false;
        if !self.clause_ahead("from", &mut continued) {
            return self.err(
                "syntax-expected",
                "expected `from <var> in <source>` in `query`",
            );
        }
        self.next(); // `from`
        let (var, vspan) = self.ident()?;
        self.expect_word("in")?;
        let mut expr = self.expr()?;

        if self.clause_ahead("where", &mut continued) {
            let wspan = self.next().span;
            let pred = self.expr()?;
            expr = Expr::Call(
                "filter".into(),
                vec![
                    expr,
                    Expr::Arrow {
                        params: vec![var.clone()],
                        body: Box::new(pred),
                        span: wspan,
                    },
                ],
                wspan,
            );
        }
        if self.clause_ahead("order", &mut continued) {
            let ospan = self.next().span;
            self.expect_word("by")?;
            let key_expr = self.expr()?;
            let desc = if self.at_ident("desc") {
                self.next();
                true
            } else {
                if self.at_ident("asc") {
                    self.next();
                }
                false
            };
            let mut sort_args = vec![
                expr,
                Expr::Arrow {
                    params: vec![var],
                    body: Box::new(key_expr),
                    span: ospan,
                },
            ];
            if desc {
                sort_args.push(Expr::Str("desc".into(), ospan));
            }
            expr = Expr::Call("sortBy".into(), sort_args, ospan);
        }
        if self.clause_ahead("limit", &mut continued) {
            let lspan = self.next().span;
            let lim = self.expr()?;
            expr = Expr::Call(
                "slice".into(),
                vec![expr, Expr::Number(0.0, lspan), lim],
                lspan,
            );
        }
        let _ = vspan;
        self.item_end()?;
        if continued && matches!(self.peek_kind(), TokenKind::Dedent) {
            self.next();
        }
        self.finish(qm, crate::cst::SyntaxKind::QueryDecl);
        Ok(Binding { name, expr, span })
    }

    /// Parse multi-line grouped `use { A, B as C, ... } from "./file.contract"`.
    pub(super) fn parse_grouped_use_names(&mut self, span: Span) -> R<Vec<UseName>> {
        self.expect_punct("{")?;
        let mut names = Vec::new();
        loop {
            self.skip_newlines();
            if self.at_punct("}") || matches!(self.peek_kind(), TokenKind::Eof) {
                break;
            }
            if self.at_slashdash() {
                let sm = self.mark();
                self.next();
                let _ = self.discarding(|p| {
                    let _ = p.ident()?;
                    if p.at_ident("as") {
                        p.next();
                        let _ = p.ident()?;
                    }
                    Ok(())
                })?;
                self.finish(sm, crate::cst::SyntaxKind::SlashdashItem);
                self.skip_newlines();
                if !self.eat_punct(",") {
                    break;
                }
                continue;
            }
            let (name, name_span) = self.ident()?;
            if names.is_empty() {
                self.names.names.insert(span, name_span);
            }
            let alias = if self.at_ident("as") {
                self.next();
                Some(self.ident()?.0)
            } else {
                None
            };
            names.push(UseName {
                name,
                alias,
                span: name_span,
            });
            self.skip_newlines();
            if !self.eat_punct(",") {
                break;
            }
        }
        self.skip_newlines();
        self.expect_punct("}")?;
        Ok(names)
    }

    /// Parse multi-line `fn` body supporting sequential `let x = expr` bindings before a final
    /// expression or indented `if`/`elif`/`else` expression (`LLP 1254.000` D1).
    pub(super) fn parse_indented_fn_body(&mut self) -> R<Expr> {
        let mut lets: Vec<(String, Expr, Span)> = Vec::new();
        while self.at_ident("let") && matches!(self.peek2(), TokenKind::Ident(_)) {
            self.next(); // `let`
            let (lname, lspan) = self.ident()?;
            self.expect_punct("=")?;
            let val = self.expr()?;
            self.newline()?;
            lets.push((lname, val, lspan));
        }
        let mut body = if self.at_ident("if") {
            self.parse_fn_if_expr("if")?
        } else {
            let e = self.expr()?;
            if !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                self.newline()?;
            }
            e
        };
        if !matches!(self.peek_kind(), TokenKind::Dedent) {
            return self.err(
                "syntax-expected-expression",
                "a `fn`'s body is `let` bindings followed by one result expression",
            );
        }
        self.next(); // Dedent
        for (name, val, span) in lets.into_iter().rev() {
            body = Expr::Let {
                name,
                value: Box::new(val),
                body: Box::new(body),
                span,
            };
        }
        Ok(body)
    }

    /// Parse an indented `if` / `elif` / `else` expression inside a `fn` body, desugaring
    /// directly to `Expr::Ternary` (`LLP 1254.000` D1).
    fn parse_fn_if_expr(&mut self, kw: &'static str) -> R<Expr> {
        let span = self.expect_word(kw)?;
        let cond = self.expr()?;
        self.eat_block_colon_newline()?;
        if !matches!(self.peek_kind(), TokenKind::Indent) {
            return Err(SyntaxError {
                id: "syntax-empty-block",
                message: format!("`{kw}` expression needs an indented body"),
                span,
            });
        }
        self.next(); // Indent
        let then_expr = self.parse_indented_fn_body()?;
        self.skip_newlines();
        let else_expr = if self.at_ident("elif") {
            self.parse_fn_if_expr("elif")?
        } else if self.at_ident("else") {
            let else_span = self.next().span;
            if self.at_ident("if") {
                return self.err(
                    "syntax-legacy-else-if",
                    "`else if` was retired in Contract Slate v1 (LLP 1248): write `elif <cond>:`",
                );
            }
            self.eat_block_colon_newline()?;
            if !matches!(self.peek_kind(), TokenKind::Indent) {
                return Err(SyntaxError {
                    id: "syntax-empty-block",
                    message: "`else` expression needs an indented body".into(),
                    span: else_span,
                });
            }
            self.next(); // Indent
            self.parse_indented_fn_body()?
        } else {
            return Err(SyntaxError {
                id: "syntax-expected",
                message: "an `if` expression inside `fn` requires a final `else:` arm".into(),
                span,
            });
        };
        Ok(Expr::Ternary(
            Box::new(cond),
            Box::new(then_expr),
            Box::new(else_expr),
            span,
        ))
    }

    /// Parse literal, inherited and parameterized styles.
    pub(super) fn parse_style_vnext(&mut self, file: &mut File) -> R<()> {
        let sm = self.mark();
        let span = self.expect_word("style")?;
        let name = self.named_ident(span)?;
        let owner = format!("style {name}");

        // Form 1: `style Child = Base with:` + indented rows
        if self.eat_punct("=") {
            let (base, _) = self.ident()?;
            self.expect_word("with")?;
            if self.at_punct("{") {
                return self.err(
                    "syntax-legacy-brace-block",
                    "braced `style ... { ... }` was retired in Contract Slate v1 (LLP 1248): write `style Child = Base with:` with indented rows",
                );
            }
            self.eat_block_colon_newline()?;
            let (attrs, media) = self.parse_indented_style_rows(&owner, true, true)?;
            unique_attrs(&attrs, &owner)?;
            file.styles.push(StyleDecl {
                name,
                base: Some(base),
                params: Vec::new(),
                attrs,
                media,
                span,
            });
            self.finish(sm, crate::cst::SyntaxKind::StyleDecl);
            return Ok(());
        }

        // Form 2: Parameterized `style chip(active: bool):`
        if self.eat_punct("(") {
            let mut params = Vec::new();
            while !self.at_punct(")") && !matches!(self.peek_kind(), TokenKind::Eof) {
                let (pname, pspan) = self.ident()?;
                self.expect_punct(":")?;
                let ty = self.type_expr()?;
                params.push(Param {
                    name: pname,
                    ty: Some(ty),
                    span: pspan,
                });
                if !self.eat_punct(",") {
                    break;
                }
            }
            self.expect_punct(")")?;
            if self.at_punct("{") {
                return self.err(
                    "syntax-legacy-brace-block",
                    "braced `style ... { ... }` was retired in Contract Slate v1 (LLP 1248): write `style name(...):` with indented rows",
                );
            }
            self.eat_block_colon_newline()?;
            let (attrs, media) = self.parse_indented_style_rows(&owner, true, true)?;
            unique_attrs(&attrs, &owner)?;
            file.styles.push(StyleDecl {
                name,
                base: None,
                params,
                attrs,
                media,
                span,
            });
            self.finish(sm, crate::cst::SyntaxKind::StyleDecl);
            return Ok(());
        }

        // Form 3: Standard constant `style Name:`
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `style Name { ... }` was retired in Contract Slate v1 (LLP 1248): write `style Name:` with indented rows",
            );
        }
        self.eat_block_colon_newline()?;
        let (attrs, media) = self.parse_indented_style_rows(&owner, false, true)?;
        unique_attrs(&attrs, &owner)?;
        file.styles.push(StyleDecl {
            name,
            base: None,
            params: Vec::new(),
            attrs,
            media,
            span,
        });
        self.finish(sm, crate::cst::SyntaxKind::StyleDecl);
        Ok(())
    }

    fn parse_indented_style_rows(
        &mut self,
        owner: &str,
        allow_expr: bool,
        allow_media: bool,
    ) -> R<(Vec<Attr>, Vec<Attr>)> {
        let mut attrs = Vec::new();
        let mut media = Vec::new();
        self.block(|p| {
            if p.at_slashdash() {
                let sm = p.mark();
                p.next();
                let _ = p.discarding(|q| {
                    let mut da = Vec::new();
                    let mut dr = Vec::new();
                    if q.at_part() {
                        q.part(&format!("`{owner}`"), !allow_expr, &mut da)?;
                    } else if q.at_state() {
                        q.state_part(&format!("`{owner}`"), !allow_expr, &mut da)?;
                    } else if q.at_punct("&") && matches!(q.peek2(), TokenKind::Punct(":")) {
                        q.parse_amp_state_block(owner, allow_expr, &mut da)?;
                    } else if q.at_ident("when") {
                        q.parse_slate_style_when(owner, allow_expr, &mut dr)?;
                    } else if q.at_media() {
                        q.parse_media_style_block(owner, allow_expr, false, &mut dr)?;
                    } else if allow_expr {
                        let _ = q.parse_one_style_row(owner, true)?;
                        q.newline()?;
                    } else {
                        let _ = q.literal_line(owner)?;
                    }
                    Ok(())
                })?;
                p.finish(sm, crate::cst::SyntaxKind::SlashdashItem);
                return Ok(());
            }
            if !allow_media && (p.at_media() || p.at_ident("when")) {
                return p.err(
                    "syntax-media-unsupported",
                    "write each media query directly in the style or element block",
                );
            }
            if p.at_part() {
                p.part(&format!("`{owner}`"), !allow_expr, &mut attrs)
            } else if p.at_state() {
                p.state_part(&format!("`{owner}`"), !allow_expr, &mut attrs)
            } else if p.at_punct("&") && matches!(p.peek2(), TokenKind::Punct(":")) {
                p.parse_amp_state_block(owner, allow_expr, &mut attrs)?;
                if matches!(p.peek_kind(), TokenKind::Newline) {
                    p.next();
                }
                Ok(())
            } else if p.at_ident("when") {
                p.parse_slate_style_when(owner, allow_expr, &mut media)?;
                Ok(())
            } else if p.at_media() {
                p.parse_media_style_block(owner, allow_expr, false, &mut media)?;
                if matches!(p.peek_kind(), TokenKind::Newline) {
                    p.next();
                }
                Ok(())
            } else if allow_expr {
                while !matches!(p.peek_kind(), TokenKind::Newline | TokenKind::Eof) {
                    let row = p.parse_one_style_row(owner, true)?;
                    attrs.push(row);
                    p.eat_punct(";");
                }
                p.newline()?;
                Ok(())
            } else {
                attrs.extend(p.literal_line(owner)?);
                Ok(())
            }
        })?;
        Ok((attrs, media))
    }

    fn parse_one_style_row(&mut self, owner: &str, allow_expr: bool) -> R<Attr> {
        let (aname, aspan) = match (self.peek_kind().clone(), self.peek2().clone()) {
            (TokenKind::Ident(n), TokenKind::Punct("=")) => (n, self.next().span),
            (TokenKind::Ident(n), TokenKind::Punct(":")) => {
                let value = match &self.tokens[(self.pos + 2).min(self.tokens.len() - 1)].kind {
                    TokenKind::Str(v) => format!("{v:?}"),
                    TokenKind::Number(v) => v.to_string(),
                    _ => "…".into(),
                };
                return self.err(
                    "syntax-expected-attr",
                    format!("`{n}:` is CSS's declaration; a line of `{owner}` is `attr=literal`: write `{n}={value}`"),
                );
            }
            (other, _) => {
                return self.err(
                    "syntax-expected-attr",
                    format!(
                        "expected `attr=value` in `{owner}`, found {}",
                        describe(&other)
                    ),
                );
            }
        };
        self.next(); // `=`
        let value = self.attr_value()?;
        let value = self.apply_physical_unit(value)?;
        self.unquoted_unit(&aname, &value)?;
        if !allow_expr {
            let timeline = matches!(aname.as_str(), "animation-timeline" | "animationTimeline")
                && matches!(value, Expr::Ident(..));
            if !timeline && !matches!(value, Expr::Number(..) | Expr::Str(..) | Expr::Bool(..)) {
                return Err(SyntaxError {
                    id: "contract-style-literal",
                    message: format!(
                        "`{aname}` in `{owner}` must be a literal: a style is constant, or add parameters `style {}(...)` for dynamic rows",
                        owner.trim_start_matches("style ")
                    ),
                    span: aspan,
                });
            }
        }
        self.record_extent(aspan);
        Ok(Attr {
            name: aname,
            value,
            span: aspan,
            written: true,
        })
    }

    fn parse_amp_state_block(
        &mut self,
        owner: &str,
        allow_expr: bool,
        attrs: &mut Vec<Attr>,
    ) -> R<()> {
        self.next(); // `&`
        let colon = self.expect_punct(":")?;
        let (state_name, sspan) = self.ident()?;
        let state = format!(":{state_name}");
        if !crate::state::STATES.contains(&state_name.as_str()) {
            return Err(SyntaxError {
                id: "syntax-state",
                message: format!(
                    "`{state}` is not a state Contract has; expected one of {}",
                    crate::state::STATES
                        .iter()
                        .map(|s| format!("`:{s}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                span: Span {
                    end_col: sspan.end_col,
                    ..colon
                },
            });
        }
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `&:state { ... }` was retired in Contract Slate v1 (LLP 1248): write `:state:` with indented rows",
            );
        }
        self.eat_block_colon_newline()?;
        let (rows, _) =
            self.parse_indented_style_rows(&format!("{owner} {state}"), allow_expr, false)?;
        for a in rows {
            let name = crate::state::state_attr(&state, &a.name);
            attrs.push(Attr { name, ..a });
        }
        Ok(())
    }

    /// Whether the line starts `@media`.
    pub(super) fn at_media(&self) -> bool {
        self.at_punct("@") && matches!(self.peek2(), TokenKind::Ident(w) if w == "media")
    }

    pub(super) fn parse_media_style_block(
        &mut self,
        owner: &str,
        allow_expr: bool,
        width_only: bool,
        out: &mut Vec<Attr>,
    ) -> R<()> {
        let mm = self.mark();
        self.next(); // `@`
        self.expect_word("media")?;
        self.expect_punct("(")?;
        let (feat, fspan) = self.ident()?;
        self.expect_punct(":")?;
        let width = if let Some(&(_, op)) = crate::grammar_table::WIDTH_FEATURES
            .iter()
            .find(|(name, _)| *name == feat)
        {
            let px = match *self.peek_kind() {
                TokenKind::Unit(n, "px") | TokenKind::Number(n) if n.is_finite() && n >= 0.0 => n,
                _ => {
                    return self.err(
                        "syntax-media-unsupported",
                        format!("write a nonnegative pixel width such as `@media ({feat}: 900px)`"),
                    )
                }
            };
            self.next();
            Some((op, px))
        } else if !width_only && feat == "prefers-reduced-motion" && self.at_ident("reduce") {
            self.next();
            None
        } else {
            let hint = if feat == "prefers-color-scheme" {
                "use `light-dark(lightVal, darkVal)` for color-scheme adaptation"
            } else if width_only {
                "use `min-width` or `max-width` on an element and put reduced motion in a style"
            } else {
                "use `min-width`, `max-width` or `prefers-reduced-motion: reduce`"
            };
            return Err(SyntaxError {
                id: "syntax-media-unsupported",
                message: format!("unsupported `@media` query in {owner}, {hint}"),
                span: fspan,
            });
        };
        self.expect_punct(")")?;
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "end the media query with `:` and indent its rows",
            );
        }
        self.eat_block_colon_newline()?;
        self.media_rows(owner, allow_expr, width, fspan, out)?;
        self.finish(mm, crate::cst::SyntaxKind::MediaBlock);
        Ok(())
    }

    pub(super) fn media_rows(
        &mut self,
        owner: &str,
        allow_expr: bool,
        width: Option<(BinOp, f64)>,
        span: Span,
        out: &mut Vec<Attr>,
    ) -> R<()> {
        let (rows, _) =
            self.parse_indented_style_rows(&format!("{owner} @media"), allow_expr, false)?;
        for mut row in rows {
            if let Some((state @ ("hover" | "focus-visible"), _)) =
                crate::state::state_of(&row.name)
            {
                return Err(SyntaxError {
                    id: "lower-media-state-literal",
                    message: format!("move `:{state}` outside the media query in {owner} so the host can apply its static values"),
                    span: row.span,
                });
            }
            let (field, op, bound) = match width {
                Some((op, px)) => {
                    row.name.insert_str(0, crate::normalize_vnext::WIDTH_PREFIX);
                    ("width", op, Expr::Number(px, span))
                }
                None => ("prefersReducedMotion", BinOp::Eq, Expr::Bool(true, span)),
            };
            let viewport = Expr::Ident(crate::EXACT_RM_RESOURCE.into(), span);
            let read = Expr::Member(Box::new(viewport), field.into(), span);
            let condition = Expr::Binary(op, Box::new(read), Box::new(bound), span);
            row.value = Expr::Ternary(
                Box::new(condition),
                Box::new(row.value),
                Box::new(Expr::None(row.span)),
                row.span,
            );
            out.push(row);
        }
        Ok(())
    }

    /// Parse top-level `api name` shared transport group (`LLP 1217.000` D4, `1223.000` D2)
    /// supporting both indented and `{ ... }` Option B blocks and empty-body inherited endpoints.
    pub(super) fn parse_api_decl(&mut self, file: &mut File) -> R<()> {
        let am = self.mark();
        let span = self.expect_word("api")?;
        let api_name = self.named_ident(span)?;
        let mut base_url = String::new();
        let mut setting = None;
        let mut shared_lines: Vec<SourceLine> = Vec::new();
        let mut endpoints: Vec<(String, Vec<Param>, TypeExpr, Vec<SourceLine>, Span)> = Vec::new();
        self.block_or_brace(|p| {
            if p.at_ident("source") {
                let sspan = p.next().span;
                let ep_name = p.named_ident(sspan)?;
                p.expect_punct("(")?;
                let mut params = Vec::new();
                while !p.at_punct(")") && !matches!(p.peek_kind(), TokenKind::Eof) {
                    let (pname, pspan) = p.ident()?;
                    p.expect_punct(":")?;
                    let ty = p.type_expr()?;
                    params.push(Param {
                        name: pname,
                        ty: Some(ty),
                        span: pspan,
                    });
                    if !p.eat_punct(",") {
                        break;
                    }
                }
                p.expect_punct(")")?;
                let shape = if p.eat_punct("->") {
                    p.type_expr()?
                } else {
                    p.expect_word("as")?;
                    p.expect_word("shape")?;
                    p.type_expr()?
                };
                let parse_ep_line = |q: &mut Self| -> R<SourceLine> {
                    let (key, kspan) = q.ident()?;
                    if matches!(key.as_str(), "get" | "post" | "patch" | "put" | "delete") {
                        let TokenKind::Str(path) = q.peek_kind().clone() else {
                            return q.err(
                                "syntax-source-line",
                                format!("expected a quoted path after `{key}`"),
                            );
                        };
                        q.next();
                        if !matches!(q.peek_kind(), TokenKind::Dedent) {
                            q.item_end()?;
                        }
                        Ok(SourceLine {
                            key: format!("__verb:{key}"),
                            words: vec![SourceWord::Quoted(path)],
                            span: kspan,
                        })
                    } else {
                        let mut words = Vec::new();
                        loop {
                            match q.peek_kind().clone() {
                                TokenKind::Str(s) => words.push(SourceWord::Quoted(s)),
                                TokenKind::Ident(w) => words.push(SourceWord::Bare(w)),
                                TokenKind::Number(_) => {
                                    let spelling = q.number_spelling(q.peek().span).to_owned();
                                    words.push(SourceWord::Number(spelling));
                                }
                                TokenKind::Newline
                                | TokenKind::Eof
                                | TokenKind::Dedent
                                | TokenKind::Punct("}" | ";") => break,
                                other => {
                                    return q.err(
                                        "syntax-source-line",
                                        format!("unexpected {} in `api` source", describe(&other)),
                                    );
                                }
                            }
                            q.next();
                        }
                        if !matches!(q.peek_kind(), TokenKind::Dedent) {
                            q.item_end()?;
                        }
                        Ok(SourceLine {
                            key,
                            words,
                            span: kspan,
                        })
                    }
                };
                // Endpoints inside an `api` supplying `url` may omit a body or write `{}` (`LLP 1223.000` D2).
                let ep_lines = if p.at_punct("{") {
                    p.block_or_brace(parse_ep_line)?
                } else {
                    p.eat_block_colon();
                    p.item_end()?;
                    if matches!(p.peek_kind(), TokenKind::Indent) {
                        p.block(parse_ep_line)?
                    } else if !base_url.is_empty() {
                        Vec::new()
                    } else {
                        return Err(SyntaxError {
                            id: "syntax-empty-block",
                            message:
                                "`source` needs a body (or inherit `url` from enclosing `api`)"
                                    .into(),
                            span: sspan,
                        });
                    }
                };
                endpoints.push((ep_name, params, shape, ep_lines, sspan));
            } else {
                let (key, kspan) = p.ident()?;
                let mut words = Vec::new();
                loop {
                    match p.peek_kind().clone() {
                        TokenKind::Str(s) => words.push(SourceWord::Quoted(s)),
                        TokenKind::Ident(w) => words.push(SourceWord::Bare(w)),
                        TokenKind::Number(_) => {
                            let spelling = p.number_spelling(p.peek().span).to_owned();
                            words.push(SourceWord::Number(spelling));
                        }
                        TokenKind::Newline
                        | TokenKind::Eof
                        | TokenKind::Dedent
                        | TokenKind::Punct("}" | ";") => break,
                        other => {
                            return p.err(
                                "syntax-source-line",
                                format!("unexpected {} in `api` header", describe(&other)),
                            );
                        }
                    }
                    p.next();
                }
                if !matches!(p.peek_kind(), TokenKind::Dedent) {
                    p.item_end()?;
                }
                if key == "url" {
                    if let Some(SourceWord::Quoted(u)) = words.first() {
                        setting = if u.contains("{env:") {
                            let name = u.strip_prefix("{env:")
                                .and_then(|s| s.strip_suffix('}'))
                                .filter(|s| !s.contains(['{', '}']) && words.len() == 1)
                                .ok_or_else(|| SyntaxError {
                                    id: "syntax-source-line",
                                    message: format!("use `{{env:NAME}}` as the entire API base URL in place of `{u}`"),
                                    span: kspan,
                                })?;
                            p.names.vnext_mut().api_settings.push((name.to_owned(), kspan));
                            Some(name.to_owned())
                        } else {
                            None
                        };
                        base_url = u.trim_end_matches('/').to_string();
                    }
                } else {
                    let line = SourceLine { key, words, span: kspan };
                    if line.key == SourceForm::Refusal.word() {
                        let invalid = |message: &str| SyntaxError {
                            id: "syntax-source-line",
                            message: message.into(),
                            span: kspan,
                        };
                        if shared_lines.iter().any(|l| l.key == line.key) {
                            return Err(invalid("Keep only one `refusal` default on an `api`."));
                        }
                        line.refusal_field(true).map_err(invalid)?;
                    }
                    if line.key == SourceForm::Live.word() {
                        return Err(SyntaxError {
                            id: "syntax-source-line",
                            message: "Move `live` from the `api` to each source whose answer must stay up to date.".into(),
                            span: kspan,
                        });
                    }
                    shared_lines.push(line);
                }
            }
            Ok(())
        })?;
        self.finish(am, crate::cst::SyntaxKind::ApiDecl);

        let url_words = |path: Option<&str>| {
            if let Some(path) =
                path.filter(|p| p.starts_with("http://") || p.starts_with("https://"))
            {
                return vec![SourceWord::Quoted(path.to_owned())];
            }
            if let Some(name) = &setting {
                let mut words = vec![SourceWord::ApiBase(name.clone())];
                words.extend(path.map(|p| SourceWord::Quoted(p.to_owned())));
                return words;
            }
            vec![SourceWord::api_url(&base_url, path)]
        };
        for (ep_name, params, shape, ep_lines, sspan) in endpoints {
            let lowered_name = format!("{api_name}__{ep_name}");
            let mut merged_lines = Vec::new();
            let mut has_url = false;
            let mut has_method = false;
            for line in ep_lines {
                if let Some(verb) = line.key.strip_prefix("__verb:") {
                    let path = match line.words.first() {
                        Some(SourceWord::Quoted(p)) => p.as_str(),
                        _ => "",
                    };
                    merged_lines.push(SourceLine {
                        key: "url".into(),
                        words: url_words(Some(path)),
                        span: line.span,
                    });
                    has_url = true;
                    let upper = verb.to_ascii_uppercase();
                    if upper != "GET" {
                        merged_lines.push(SourceLine {
                            key: "method".into(),
                            words: vec![SourceWord::Quoted(upper)],
                            span: line.span,
                        });
                        has_method = true;
                    }
                } else {
                    if line.key == "url" {
                        has_url = true;
                    }
                    if line.key == "method" {
                        has_method = true;
                    }
                    merged_lines.push(line);
                }
            }
            if !has_url && !base_url.is_empty() {
                merged_lines.insert(
                    0,
                    SourceLine {
                        key: "url".into(),
                        words: url_words(None),
                        span: sspan,
                    },
                );
            }
            for sh in &shared_lines {
                if sh.key == "method" && has_method {
                    continue;
                }
                if sh.key != "header" && merged_lines.iter().any(|l| l.key == sh.key) {
                    continue;
                }
                merged_lines.push(sh.clone());
            }
            self.names
                .vnext_mut()
                .api_aliases
                .insert((api_name.clone(), ep_name), lowered_name.clone());
            self.names
                .vnext_mut()
                .source_shapes
                .insert(lowered_name.clone(), shape.clone());
            file.sources.push(SourceDecl {
                name: lowered_name,
                params,
                profile: SourceProfile::Shape,
                shape,
                lines: merged_lines,
                span: sspan,
            });
        }
        Ok(())
    }

    /// Resolve `api.endpoint` or plain `sourceName` in a `resource` or `send`.
    pub(super) fn parse_source_target(&mut self, owner: Span) -> R<String> {
        let first = self.source_ident(owner)?;
        if self.eat_punct(".") {
            let (ep, _) = self.ident()?;
            if let Some(lowered) = self
                .names
                .vnext()
                .and_then(|v| v.api_aliases.get(&(first.clone(), ep.clone())))
                .cloned()
            {
                Ok(lowered)
            } else {
                Ok(format!("{first}__{ep}"))
            }
        } else {
            Ok(first)
        }
    }

    /// Parse top-level compile-time assertion (`assert lhs === rhs`, `assert expr`,
    /// or `assert Component(props...) { do ...; expect ... }` per `LLP 1223.002` D2).
    pub(super) fn parse_assert_decl(&mut self) -> R<()> {
        let am = self.mark();
        let span = self.expect_word("assert")?;
        if self.looks_like_assert_scenario() {
            return self.parse_assert_scenario(am, span);
        }
        let lhs = self.expr_for_assert()?;
        let rhs = if self.eat_punct("===") {
            Some(self.expr()?)
        } else {
            None
        };
        self.newline()?;
        self.finish(am, crate::cst::SyntaxKind::AssertDecl);
        self.names
            .vnext_mut()
            .asserts
            .push(AssertDecl { lhs, rhs, span });
        Ok(())
    }

    /// Lookahead disambiguation for `assert Component(...) { ... }` / indented scenario block
    /// vs pure expression `assert Shape(...).field === ...` (`LLP 1223.002` D2).
    fn looks_like_assert_scenario(&self) -> bool {
        let TokenKind::Ident(name) = self.peek_kind() else {
            return false;
        };
        if !name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            return false;
        }
        if !matches!(self.peek2(), TokenKind::Punct("(")) {
            return false;
        }
        let mut depth = 0usize;
        let mut i = self.pos + 1;
        while let Some(tok) = self.tokens.get(i) {
            match tok.kind {
                TokenKind::Punct("(") => depth += 1,
                TokenKind::Punct(")") => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        let next = self.tokens.get(i + 1).map(|t| &t.kind);
                        let after = self.tokens.get(i + 2).map(|t| &t.kind);
                        let after2 = self.tokens.get(i + 3).map(|t| &t.kind);
                        return matches!(next, Some(TokenKind::Punct("{")))
                            || (matches!(next, Some(TokenKind::Punct(":")))
                                && matches!(after, Some(TokenKind::Newline))
                                && matches!(after2, Some(TokenKind::Indent)))
                            || (matches!(next, Some(TokenKind::Newline))
                                && matches!(after, Some(TokenKind::Indent)));
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn parse_assert_scenario(
        &mut self,
        am: Option<crate::parser::blocks::CstMark>,
        span: Span,
    ) -> R<()> {
        let (component, _) = self.ident()?;
        let mut dummy = Vec::new();
        let mut args = Vec::new();
        self.parse_paren_element_args(&component, &mut dummy, &mut args)?;
        if !dummy.is_empty() {
            return Err(SyntaxError {
                id: "syntax-expected",
                message: format!(
                    "`assert {component}(...)` expects named `prop=expr` arguments, not positional arguments"
                ),
                span: dummy[0].span(),
            });
        }
        let steps = self.block_or_brace(|p| {
            if p.at_ident("do") {
                let dspan = p.next().span;
                let (action, _) = p.ident()?;
                let args = if p.eat_punct("(") {
                    let mut list = Vec::new();
                    while !p.at_punct(")") && !matches!(p.peek_kind(), TokenKind::Eof) {
                        list.push(p.expr()?);
                        if !p.eat_punct(",") {
                            break;
                        }
                    }
                    p.expect_punct(")")?;
                    list
                } else {
                    Vec::new()
                };
                p.item_end()?;
                Ok(AssertStep::Do {
                    action,
                    args,
                    span: dspan,
                })
            } else if p.at_ident("expect") {
                let espan = p.next().span;
                let lhs = p.expr_for_assert()?;
                let rhs = if p.eat_punct("===") {
                    Some(p.expr()?)
                } else {
                    None
                };
                p.item_end()?;
                Ok(AssertStep::Expect {
                    lhs,
                    rhs,
                    span: espan,
                })
            } else {
                let other = p.peek_kind().clone();
                p.err(
                    "syntax-expected",
                    format!(
                        "expected `do <action>(...)` or `expect <expr>` inside `assert {component}` scenario, found {}",
                        describe(&other)
                    ),
                )
            }
        })?;
        self.finish(am, crate::cst::SyntaxKind::AssertScenario);
        self.names
            .vnext_mut()
            .assert_scenarios
            .push(AssertScenarioDecl {
                component,
                args,
                steps,
                span,
            });
        Ok(())
    }

    /// Parse LHS of `assert` stopping cleanly before `===`.
    fn expr_for_assert(&mut self) -> R<Expr> {
        let prev = self.stop_before_strict_eq;
        self.stop_before_strict_eq = true;
        let res = self.expr();
        self.stop_before_strict_eq = prev;
        res
    }

    /// Parse top-level source-resident preview:
    /// `preview "Cart · Empty" (scheme="dark", text-scale=1.5)` + optional `provide` + body.
    pub(super) fn parse_preview_decl(&mut self) -> R<()> {
        let pm = self.mark();
        let span = self.expect_word("preview")?;
        let TokenKind::Str(name) = self.peek_kind().clone() else {
            return self.err(
                "syntax-expected",
                "expected a quoted preview name, e.g. `preview \"Cart · Empty\"`",
            );
        };
        self.next();
        let mut options = Vec::new();
        if self.at_punct("(") {
            let mut dummy = Vec::new();
            self.parse_paren_element_args("preview", &mut dummy, &mut options)?;
        }
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `preview ... { ... }` was retired in Contract Slate v1 (LLP 1248): write `preview \"Name\":` with an indented body",
            );
        }
        let mut provides = Vec::new();
        self.eat_block_colon_newline()?;
        let body = if matches!(self.peek_kind(), TokenKind::Indent) {
            self.next();
            if self.at_ident("provide") {
                provides = self.parse_preview_provide()?;
            }
            self.view_rest()?
        } else {
            Vec::new()
        };
        self.finish(pm, crate::cst::SyntaxKind::PreviewDecl);
        self.names.vnext_mut().previews.push(PreviewDecl {
            name,
            options,
            provides,
            body,
            span,
        });
        Ok(())
    }

    fn parse_preview_provide(&mut self) -> R<Vec<Binding>> {
        self.expect_word("provide")?;
        let mut provides = Vec::new();
        let mut seen = std::collections::HashMap::new();
        for b in self.block_or_brace(|p| {
            let (name, span) = p.ident()?;
            p.expect_punct("=")?;
            let expr = p.expr()?;
            p.item_end()?;
            Ok(Binding { name, expr, span })
        })? {
            if let Some(first) = seen.insert(b.name.clone(), b.span) {
                return duplicate("provided name", &b.name, b.span, first);
            }
            provides.push(b);
        }
        Ok(provides)
    }

    /// Parse top-level capability-closed header:
    /// `app Notes uses [http("https://notes.example"), routes, timers]`
    pub(super) fn parse_app_decl(&mut self) -> R<()> {
        let am = self.mark();
        let span = self.expect_word("app")?;
        let root = self.named_ident(span)?;
        let mut capabilities = Vec::new();
        if self.at_ident("uses") {
            self.next();
            self.expect_punct("[")?;
            while !self.at_punct("]") && !matches!(self.peek_kind(), TokenKind::Eof) {
                if self.at_slashdash() {
                    let sm = self.mark();
                    self.next();
                    let _ = self.discarding(|p| {
                        let (cap, _) = p.ident()?;
                        if cap == "http" {
                            p.expect_punct("(")?;
                            let _ = p.str_lit("an origin URL")?;
                            p.expect_punct(")")?;
                        }
                        Ok(())
                    })?;
                    self.finish(sm, crate::cst::SyntaxKind::SlashdashItem);
                    if !self.eat_punct(",") {
                        break;
                    }
                    continue;
                }
                let (cap, cspan) = self.ident()?;
                match cap.as_str() {
                    "http" => {
                        self.expect_punct("(")?;
                        let TokenKind::Str(origin) = self.peek_kind().clone() else {
                            return self.err(
                                "syntax-expected",
                                "`http(...)` expects a quoted origin URL, e.g. `http(\"https://notes.example\")`",
                            );
                        };
                        self.next();
                        self.expect_punct(")")?;
                        capabilities.push(AppCapability::Http(origin, cspan));
                    }
                    "routes" => capabilities.push(AppCapability::Routes(cspan)),
                    "timers" => capabilities.push(AppCapability::Timers(cspan)),
                    "storage" => capabilities.push(AppCapability::Storage(cspan)),
                    other => capabilities.push(AppCapability::Named(other.to_string(), cspan)),
                }
                if !self.eat_punct(",") {
                    break;
                }
            }
            self.expect_punct("]")?;
        }
        self.newline()?;
        self.finish(am, crate::cst::SyntaxKind::AppDecl);
        let vn = self.names.vnext_mut();
        if let Some(first) = &vn.app {
            return duplicate("app", &root, span, first.span);
        }
        vn.app = Some(AppDecl {
            root,
            capabilities,
            span,
        });
        Ok(())
    }

    /// Parse top-level build-time typed static data declaration (`LLP 1234` D1, `LLP 1254.001` D1):
    /// - `data <name>: <Type> [where <pred>] from "<relative-path>"`
    /// - `data <name>: <Type> [where <pred>] = <const-expr>`
    pub(super) fn parse_data_decl(&mut self) -> R<()> {
        let dm = self.mark();
        let span = self.expect_word("data")?;
        let name = self.named_ident(span)?;
        self.expect_punct(":")?;
        let ty = self.type_expr()?;
        self.parse_optional_refinement(crate::ast::vnext::RefinementTarget::Data {
            name: name.clone(),
        })?;
        let (path, inline_expr, path_span) = if self.eat_punct("=") {
            let expr = self.expr()?;
            let expr_span = expr.span();
            (String::new(), Some(expr), expr_span)
        } else {
            self.expect_word("from")?;
            let path_span = self.peek().span;
            let path = match self.peek_kind().clone() {
                TokenKind::Str(s) => {
                    self.next();
                    s
                }
                other => {
                    return self.err(
                        "syntax-expected-path",
                        format!(
                            "expected a relative file path in quotes after `from`, found {}",
                            describe(&other)
                        ),
                    );
                }
            };
            (path, None, path_span)
        };
        self.newline()?;
        self.finish(dm, crate::cst::SyntaxKind::DataDecl);
        let vn = self.names.vnext_mut();
        if let Some(first) = vn.data_decls.iter().find(|d| d.name == name) {
            return duplicate("data", &name, span, first.span);
        }
        vn.data_decls.push(crate::ast::vnext::DataDecl {
            name,
            ty,
            path,
            inline_expr,
            span,
            path_span,
            loaded: None,
        });
        Ok(())
    }
}
