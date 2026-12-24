//! A component and its sections. When the parser recovers, a refused
//! member (a `state`, `derive`, `resource`, `mutation`, `action`, `task` or
//! `sequence`) is recorded and skipped, and the component keeps the rest, so
//! later passes still check it; what they report because the member is
//! missing is left out (`Parser::hidden`). A component whose view is refused is refused
//! whole: without its view, later passes would refuse the component itself.

use super::*;
use crate::members::MembersLine;

impl Parser<'_> {
    pub(super) fn component(&mut self) -> R<Component> {
        let from = self.hidden.len();
        let c = self.component_body("component")?;
        // A component whose `members` lines name other files has members
        // read there too, so its refused members' names are not scoped.
        if c.members.lines.is_empty() {
            let last = self.tokens[..self.pos]
                .iter()
                .rev()
                .find(|t| {
                    !matches!(
                        t.kind,
                        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::Eof
                    )
                })
                .map_or(c.span.line, |t| t.span.line);
            for h in &mut self.hidden[from..] {
                h.lines = Some((c.span.line, last));
            }
        }
        Ok(c)
    }

    /// A members file's `members Name` block (LLP 1091.002 D2): a
    /// component's body holding members only.
    pub(super) fn members_block(&mut self) -> R<Component> {
        self.component_body("members")
    }

    fn component_body(&mut self, keyword: &'static str) -> R<Component> {
        let cm = self.mark();
        let block = keyword == "members";
        let span = self.expect_word(keyword)?;
        // Reset with each top-level declaration.
        self.in_block = block;
        let name = self.named_ident(span)?;
        let inline_props = if !block {
            self.parse_component_inline_params(&name)?
        } else {
            Vec::new()
        };
        let has_inline_slots = self
            .names
            .vnext()
            .and_then(|v| v.named_slots.get(&name))
            .is_some_and(|s| !s.is_empty());
        if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `{ ... }` component bodies were retired in Contract Slate v1 (LLP 1248): write `component Name:` with an indented body",
            );
        }
        self.eat_block_colon_newline()?;
        let mut c = Component {
            name,
            props: inline_props,
            binding: None,
            injects: Vec::new(),
            provides: Vec::new(),
            slot: has_inline_slots,
            unnamed_slot: false,
            exposes: Vec::new(),
            states: Vec::new(),
            persist: Vec::new(),
            derives: Vec::new(),
            resources: Vec::new(),
            mutations: Vec::new(),
            actions: Vec::new(),
            tasks: Vec::new(),
            sequences: Vec::new(),
            tools: Vec::new(),
            requires: Vec::new(),
            properties: Vec::new(),
            view: Vec::new(),
            params: Default::default(),
            anatomy: Default::default(),
            members: Default::default(),
            span,
        };
        if !matches!(self.peek_kind(), TokenKind::Indent) {
            return self.err("syntax-empty-component", "a component needs a body");
        }
        self.bump();
        let mut binding = None;
        let mut sections: Vec<(&'static str, Span)> = Vec::new();
        loop {
            match self.peek_kind() {
                TokenKind::Dedent => {
                    self.bump();
                    break;
                }
                TokenKind::Eof => break,
                TokenKind::Newline | TokenKind::Punct(";") => {
                    self.bump();
                }
                TokenKind::Punct("/-") => {
                    let sm = self.mark();
                    self.bump();
                    let _ = self.discarding(|p| {
                        let mut dummy = c.clone();
                        if let TokenKind::Ident(w) = p.peek_kind().clone() {
                            match w.as_str() {
                                "state" | "derive" | "resource" | "mutation" | "action"
                                | "task" | "sequence" | "tool" => p.member(&mut dummy, &w),
                                "fragment" => p.parse_fragment_member(&dummy.name),
                                "chrome" => p.parse_chrome_member(&dummy.name),
                                "query" => p.parse_query_member().map(|_| ()),
                                "in" | "in-out" | "event" | "out" => {
                                    p.parse_directional_member(&mut dummy, &w)
                                }
                                "props" | "inject" => {
                                    p.bump();
                                    let _ = p.block_or_brace(|q| {
                                        let _ = q.ident()?;
                                        q.expect_punct(":")?;
                                        let _ = q.type_expr()?;
                                        if q.eat_punct("=") {
                                            let _ = q.expr()?;
                                        }
                                        q.item_end()?;
                                        Ok(())
                                    })?;
                                    Ok(())
                                }
                                _ => {
                                    p.skip_member(p.pos);
                                    Ok(())
                                }
                            }
                        } else {
                            p.err(
                                "syntax-expected-section",
                                "expected a component member after `/-`",
                            )
                        }
                    })?;
                    self.finish(sm, crate::cst::SyntaxKind::SlashdashItem);
                }
                TokenKind::Ident(w) => {
                    let section_kind: Option<&'static str> = match w.as_str() {
                        "bind" => Some("bind"),
                        "props" => Some("props"),
                        "inject" => Some("inject"),
                        "provide" => Some("provide"),
                        "slot" if !matches!(self.peek2(), TokenKind::Ident(_)) => Some("slot"),
                        "view" => Some("view"),
                        "params" => Some("params"),
                        "parts" => Some("parts"),
                        _ => None,
                    };
                    if block && (section_kind.is_some() || w == "members") {
                        let w = w.clone();
                        return self.err(
                            "syntax-members-section",
                            format!(
                                "a `members` block holds `state`, `derive`, `resource`, \
                                 `mutation`, `action`, `task` and `sequence`; write `{w}` in \
                                 the component's own body (LLP 1091.002 D3)"
                            ),
                        );
                    }
                    if let Some(sec) = section_kind {
                        let section_span = self.peek().span;
                        if let Some((_, first)) = sections.iter().find(|(name, _)| *name == sec) {
                            return duplicate("component section", sec, section_span, *first);
                        }
                        sections.push((sec, section_span));
                    }
                    match w.as_str() {
                        "bind" => {
                            let span = self.bump();
                            let (value, _) = self.ident()?;
                            self.expect_punct("=")?;
                            let (edit, _) = self.ident()?;
                            self.newline()?;
                            binding = Some((value, edit, span));
                        }
                        "props" | "inject" => {
                            let is_props = w == "props";
                            self.bump();
                            let comp_name = c.name.clone();
                            let list = self.block_or_brace(|p| {
                                let (name, span) = p.ident()?;
                                p.expect_punct(":")?;
                                let ty = p.type_expr()?;
                                if is_props {
                                    p.parse_optional_refinement(
                                        crate::ast::vnext::RefinementTarget::Prop {
                                            component: comp_name.clone(),
                                            prop: name.clone(),
                                        },
                                    )?;
                                }
                                if p.eat_punct("=") {
                                    let def = p.expr()?;
                                    p.names
                                        .vnext_mut()
                                        .prop_defaults
                                        .insert((comp_name.clone(), name.clone()), def);
                                }
                                p.item_end()?;
                                Ok(Param {
                                    name,
                                    ty: Some(ty),
                                    span,
                                })
                            })?;
                            if is_props {
                                c.props.extend(list);
                            } else {
                                c.injects = list;
                            }
                        }
                        // @ref LLP 1035.005.000 D9 — one binding per line; a
                        // bare name provides the in-scope value of that name.
                        "provide" | "slot" => {
                            let slot = w == "slot";
                            self.bump();
                            if slot {
                                c.slot = true;
                                if matches!(self.peek_kind(), TokenKind::Ident(_)) {
                                    let (name, _) = self.ident()?;
                                    self.names.vnext_mut().declare_slot(&c.name, name, false);
                                    self.newline()?;
                                    continue;
                                }
                                c.unnamed_slot = true;
                                if !self.at_punct(":") && !matches!(self.peek2(), TokenKind::Indent)
                                {
                                    self.newline()?;
                                    continue;
                                }
                            }
                            let bindings = if slot {
                                &mut c.exposes
                            } else {
                                &mut c.provides
                            };
                            let mut names = std::collections::HashMap::new();
                            for b in self.block_or_brace(|p| {
                                let start = p.pos;
                                let (name, span) = p.ident()?;
                                let expr = if p.eat_punct("=") {
                                    p.expr()?
                                } else {
                                    let mut read = Expr::Ident(name.clone(), span);
                                    p.record_expression(start, &mut read);
                                    read
                                };
                                p.item_end()?;
                                Ok(Binding { name, expr, span })
                            })? {
                                if let Some(first) = names.insert(b.name.clone(), b.span) {
                                    return duplicate("provided name", &b.name, b.span, first);
                                }
                                bindings.push(b);
                            }
                        }
                        "in" => self.parse_directional_member(&mut c, "in")?,
                        "in-out" => self.parse_directional_member(&mut c, "in-out")?,
                        "event" => self.parse_directional_member(&mut c, "event")?,
                        "out" => self.parse_directional_member(&mut c, "out")?,
                        "fragment" => {
                            self.parse_fragment_member(&c.name)?;
                        }
                        "chrome" => {
                            self.parse_chrome_member(&c.name)?;
                        }
                        "query" => {
                            let binding = self.parse_query_member()?;
                            c.derives.push(binding);
                        }
                        // @ref LLP 1091.002 D1 — the loader splices the
                        // file's members in where this line stands.
                        "members" => {
                            let span = self.bump();
                            let TokenKind::Str(path) = self.peek_kind() else {
                                return self.err(
                                    "syntax-expected-path",
                                    "expected the members file's path in quotes, like \
                                     `members \"./composer.contract\"`",
                                );
                            };
                            let path = path.clone();
                            self.bump();
                            self.newline()?;
                            let at = crate::members::Splice::after(&c);
                            c.members.lines.push(MembersLine { path, at, span });
                        }
                        "params" => c.params.list = self.params_section()?,
                        "parts" => c.anatomy.parts = self.parts_section()?,
                        "view" => {
                            self.bump();
                            if self.at_punct("{") {
                                return self.err(
                                    "syntax-legacy-brace-block",
                                    "braced `view { ... }` was retired in Contract Slate v1 (LLP 1248): write `view:` with an indented body",
                                );
                            }
                            self.eat_block_colon_newline()?;
                            c.view = self.view_block()?;
                            // `part=` is the anatomy's, never a node's (LLP 1139 D2).
                            c.anatomy.marks = crate::anatomy::take_marks(&mut c.view);
                        }
                        "always" | "after" | "never" => {
                            c.properties.push(self.property_decl()?);
                        }
                        "requires" => {
                            c.requires.push(self.requires_clause()?);
                        }
                        member_kind @ ("state" | "derive" | "resource" | "mutation" | "action"
                        | "task" | "sequence" | "tool") => {
                            let kind: &'static str = match member_kind {
                                "state" => "state",
                                "derive" => "derive",
                                "resource" => "resource",
                                "mutation" => "mutation",
                                "action" => "action",
                                "task" => "task",
                                "sequence" => "sequence",
                                _ => "tool",
                            };
                            let start = self.pos;
                            if let Err(e) = self.member(&mut c, kind) {
                                if !self.recover {
                                    return Err(e);
                                }
                                if let Some(TokenKind::Ident(name)) =
                                    self.tokens.get(start + 1).map(|t| &t.kind)
                                {
                                    self.hidden.push(Hidden {
                                        name: name.clone(),
                                        kind: kind.into(),
                                        component: Some(c.name.clone()),
                                        lines: None,
                                    });
                                }
                                self.recovered.push(e);
                                self.skip_member(start);
                            }
                        }
                        // @ref LLP 1035.005.000 D8 — accepted assertion text
                        // that compiled to nothing promised more than a comment.
                        "contract" => {
                            return self.err(
                                "syntax-contract-block",
                                "a component's `contract` section is not part of Contract: \
                                 write the assertions as `test` blocks in `app.test.contract` \
                                 (LLP 1017 P7)",
                            )
                        }
                        "timer" | "interval" => {
                            let kind = w.clone();
                            let end = self.tokens[self.pos..]
                                .iter()
                                .position(|t| t.kind == TokenKind::Newline)
                                .map_or(self.tokens.len(), |n| self.pos + n);
                            return self.err(
                                "syntax-unknown-section",
                                names::timer_hint(&kind, &self.tokens[self.pos + 1..end]),
                            );
                        }
                        other => {
                            let msg =
                                format!("unknown section `{other}`{}", names::section_hint(other));
                            return self.err("syntax-unknown-section", msg);
                        }
                    }
                }
                // A one-line declaration continued on an indented line (a
                // resource's `else` under it).
                TokenKind::Indent
                    if matches!(self.peek2(), TokenKind::Ident(w)
                        if matches!(w.as_str(), "else" | "then" | "refreshes" | "as")) =>
                {
                    let TokenKind::Ident(w) = self.peek2() else {
                        unreachable!()
                    };
                    let w = w.clone();
                    let example = if w == "else" {
                        " (like `resource tasks = loadTasks() as shape Task[] else empty()`)"
                    } else {
                        ""
                    };
                    return self.err(
                        "syntax-expected-section",
                        format!(
                            "`{w} …` is indented under the line above, and a declaration is one \
                             line: join them{example}"
                        ),
                    );
                }
                other => {
                    let found = describe(other);
                    if let Some(e) = self.continued_expression("syntax-expected-section") {
                        return e;
                    }
                    return self.err(
                        "syntax-expected-section",
                        format!("expected a section, found {found}"),
                    );
                }
            }
        }
        if let Some((value, edit, span)) = binding {
            c.binding = Some(Box::new(c.binding_pair(&value, &edit, span)?));
        }
        self.finish(cm, crate::cst::SyntaxKind::ComponentDecl);
        Ok(c)
    }

    /// One member of a component's body, added to `c`.
    fn member(&mut self, c: &mut Component, w: &str) -> R<()> {
        match w {
            "state" | "derive" => {
                let span = self.bump();
                let name = self.named_ident(span)?;
                // @ref LLP 1116.015 D2 — `state x: T = …` declares the type.
                let declared = if w == "state" && self.eat_punct(":") {
                    let ty = self.type_expr()?;
                    self.parse_optional_refinement(crate::ast::vnext::RefinementTarget::State {
                        component: c.name.clone(),
                        state: name.clone(),
                    })?;
                    Some(ty)
                } else {
                    self.type_annotation(w, &name, ":")?;
                    None
                };
                self.expect_punct("=")?;
                self.on_its_line(w)?;
                let expr = self.expr()?;
                let none = matches!(expr, Expr::None(_));
                self.type_annotation(w, &name, if none { "as none" } else { "as" })?;
                let persist = self.persist_word(w, &name)?;
                self.item_end()?;
                if let Some(span) = persist {
                    c.persist.push(Persist {
                        name: name.clone(),
                        span,
                    });
                }
                let expr = match declared {
                    Some(ty) => Expr::Typed(Box::new(expr), ty, span),
                    None => expr,
                };
                let b = Binding { name, expr, span };
                if w == "state" {
                    c.states.push(b)
                } else {
                    c.derives.push(b)
                }
            }
            "resource" => c.resources.push(self.resource()?),
            "mutation" => c.mutations.push(self.mutation(&mut c.actions)?),
            "action" => c.actions.push(self.action(&c.name)?),
            "task" => c.tasks.push(self.task()?),
            "tool" => self.tool(c)?,
            _ => c.sequences.push(self.sequence()?),
        }
        Ok(())
    }

    /// Past a refused member that began at token `start`: to the next token
    /// that begins a line at the member's own depth, or to the `Dedent` that
    /// closes the component, never before where the refusal stopped.
    fn skip_member(&mut self, start: usize) {
        let failed = self.pos;
        let mut depth = 0usize;
        let mut i = start;
        while i < self.tokens.len() {
            match self.tokens[i].kind {
                TokenKind::Eof => break,
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent if depth == 0 => break,
                TokenKind::Dedent => depth -= 1,
                TokenKind::Newline => {}
                _ if depth == 0
                    && i > start
                    && i >= failed
                    && matches!(
                        self.tokens[i - 1].kind,
                        TokenKind::Newline | TokenKind::Dedent
                    ) =>
                {
                    break
                }
                _ => {}
            }
            i += 1;
        }
        self.pos = i;
        self.refresh_last_content();
    }
}
