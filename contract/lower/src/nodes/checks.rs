use super::*;

impl Lowerer<'_> {
    pub(super) fn check_dialog_bind(
        &mut self,
        tag: &str,
        expanded: &mut std::borrow::Cow<'_, [Attr]>,
        arm: Option<ArmsId>,
    ) -> Result<(), LowerError> {
        if tag == "dialog" {
            if let Some(pos) = expanded.iter().position(|a| a.name == "bind") {
                let a = expanded.to_mut().remove(pos);
                if let Some(sites) = &mut self.sites {
                    sites.dialog_bind.get_or_insert(a.span);
                }
                if self.cx.shortcut_platform == Some("tvos") {
                    return err("lower-attr-tag", "This host does not support dialog `bind`. Use an explicit confirmation view.", a.span);
                }
                let mut owner = arm;
                while let Some(id) = owner {
                    let plan = self.b.plan();
                    let region = plan.region(plan.arm(id).region);
                    if region.kind == exact_plan::RegionKind::Each {
                        return err("lower-attr-tag", "Put the dialog with `bind` outside the repeated rows, beside their container.", a.span);
                    }
                    owner = region.arm;
                }
            }
        }
        Ok(())
    }

    pub(super) fn check_field_and_menu(
        &mut self,
        tag: &str,
        parent_tag: Option<&str>,
        expanded: &[Attr],
        span: &Span,
        t: &tags::Tag,
    ) -> Result<(), LowerError> {
        if let Some(atoms) = atoms::check_field(tag, expanded)? {
            if let Some(sites) = &mut self.sites {
                sites.atoms.get_or_insert(atoms);
                if !expanded.iter().any(|a| a.name == "atomFaces") {
                    sites.undrawn_atoms.get_or_insert(atoms);
                }
                let has = |name| expanded.iter().any(|a| a.name == name);
                let styled = atoms::is_markdown(expanded) || has("atompress");
                if tag == "textarea" && styled {
                    sites.apple_atoms.get_or_insert(atoms);
                }
            }
        }
        values::check_paragraph_dirs(tag, expanded)?;
        menus::check_menu_remove(expanded, parent_tag.is_none())?;
        menus::check_menu_keys(expanded, parent_tag.is_none())?;
        self.anchors.record(
            expanded,
            self.cx.shortcut_platform,
            t.node_type != NodeType::Head,
        )?;
        menus::check_invoker(tag, expanded)?;
        crate::tips::check(&mut self.cx, expanded, *span)?;
        crate::alert_parts::check_authored(expanded)?;
        tags::check_exclusion(t, expanded, self.parent_positioned)?;
        Ok(())
    }

    pub(super) fn check_inline_content<'a>(
        &self,
        tag: &str,
        parent_tag: Option<&str>,
        attrs: &[Attr],
        expanded: &'a [Attr],
        in_text: bool,
        in_svg: bool,
    ) -> Result<Option<&'a Attr>, LowerError> {
        let vertical =
            shorthands::check_writing_mode(expanded, tag == "text" && !in_text && !in_svg)?;
        if vertical.is_some() {
            shorthands::check_vertical_spacing(expanded)?;
            // A class choice can already have split logical pairs into physical sides.
            if let Some(class) = attrs.iter().find(|a| a.name == "class") {
                let tree = contract_syntax::class::fold_expr(&class.value);
                for (name, _) in contract_syntax::class::style_names(&tree) {
                    if let Some(rows) = self.styles.get(name) {
                        shorthands::check_vertical_spacing(rows)?;
                    }
                }
            }
        }
        shorthands::check_text_box(tag, parent_tag, expanded, vertical.is_some())?;
        // @ref LLP 1011.002 D3 — the one box `vertical-align` moves.
        let inline_image = tag == "image" && parent_tag.is_some_and(tags::paragraph);
        if let Some(a) = expanded.iter().find(|a| a.name == "-exact-video-start") {
            if tag != "video"
                || !matches!(
                    self.cx.shortcut_platform,
                    None | Some("ios" | "macos" | "android" | "linux")
                )
            {
                let why = match self.cx.shortcut_platform {
                    Some("web") => "Remove `-exact-video-start` on the web. The browser chooses the rendition of a stream.",
                    _ => "Remove `-exact-video-start`. It belongs on a video in an Android, Linux or standalone iOS or macOS app.",
                };
                return err("lower-attr-tag", why, a.span);
            }
            if !matches!(&a.value, Expr::Str(word, _) if word == "best") {
                return err(
                    "lower-attr-value",
                    r#"Write `-exact-video-start="best"` or omit it for the ordinary start."#,
                    a.span,
                );
            }
        }
        crate::images::check_tag(tag, expanded, self.cx.shortcut_platform)?;
        if inline_image {
            crate::images::check_box_in_text(expanded)?;
        }
        if let Some(a) = expanded.iter().find(|a| a.name == "vertical-align") {
            if !inline_image && !matches!(tag, "th" | "td") {
                return err(
                    "lower-attr-tag",
                    format!(
                        "`vertical-align` aligns an `image` in a paragraph's text or a table cell's content, not `{tag}`"
                    ),
                    a.span,
                );
            }
        }
        // @ref LLP 1034 §8 — an inline run paints in its paragraph's
        // scheme: no host gives a run an appearance of its own.
        if in_text && matches!(tag, "text" | "strong" | "em" | "time") {
            if let Some(a) = expanded.iter().find(|a| a.name == "color-scheme") {
                return Err(LowerError {
                            id: "lower-attr-tag",
                            message: "`color-scheme` on an inline `text` run: a run paints in its paragraph's scheme; set it on the paragraph or a box above".into(),
                            span: a.span,
                        });
            }
            if let Some(a) = expanded.iter().find(|a| a.name == "truncationchange") {
                return Err(LowerError {
                    id: "lower-attr-tag",
                    message: "`truncationchange` on an inline `text` run: the whole paragraph is cut, not a run of it. Put it on the paragraph".into(),
                    span: a.span,
                });
            }
        }
        Ok(vertical)
    }

    pub(super) fn check_control_attributes(
        &mut self,
        tag: &str,
        parent_tag: Option<&str>,
        expanded: &[Attr],
        kind: Option<&str>,
    ) -> Result<(), LowerError> {
        if let Some(a) = expanded.iter().find(|a| a.name == "-exact-confirm-leave") {
            if let Some(sites) = &mut self.sites {
                sites.confirm_leave.get_or_insert(a.span);
            }
        }
        search::check_header(tag, parent_tag, expanded)?;
        search::check_placement(tag, self.in_header, expanded)?;
        if let Some(attr) = expanded.iter().find(|a| a.name == "toolbarPlacement") {
            let mut words = Vec::new();
            crate::values::string_leaves(&attr.value, &mut words);
            if words.iter().any(|(word, _)| *word == "menu") {
                if !self.in_header || tag != "row" || !matches!(attr.value, Expr::Str(..)) {
                    return Err(LowerError {
                        id: "lower-attr-tag",
                        message: r#"Write toolbarPlacement="menu" as a literal on a named header group or use a button that opens a menu."#.into(),
                        span: attr.span,
                    });
                }
                if let Some(sites) = &mut self.sites {
                    sites.compact_group.get_or_insert(attr.span);
                }
            }
            if words.iter().any(|(word, _)| *word == "title") {
                controls::check_title_editor(tag, parent_tag, expanded, attr)?;
                if let Some(sites) = &mut self.sites {
                    sites.title_editor.get_or_insert(attr.span);
                }
            }
            if words
                .iter()
                .any(|(word, _)| matches!(*word, "pinned-trailing" | "overflow"))
            {
                if !self.in_header || tag != "button" || !matches!(attr.value, Expr::Str(..)) {
                    return Err(LowerError {
                        id: "lower-attr-tag",
                        message: r#"Write toolbarPlacement="pinned-trailing" or toolbarPlacement="overflow" as a literal on an action button in the route's first native header. Elsewhere use a button that opens a menu."#.into(),
                        span: attr.span,
                    });
                }
                if let Some(sites) = &mut self.sites {
                    sites.bar_placement.get_or_insert(attr.span);
                }
            }
        }
        if let Some(priority) = expanded
            .iter()
            .find(|a| a.name == "-exact-visibility-priority")
        {
            if let Some(sites) = &mut self.sites {
                if self.in_bottom_toolbar {
                    sites.bottom_priority.get_or_insert(priority.span);
                } else {
                    sites.visibility_priority.get_or_insert(priority.span);
                }
            }
            if !(self.in_header || self.in_bottom_toolbar) || tag != "button" {
                return Err(LowerError {
                    id: "lower-attr-tag",
                    message: "Use `-exact-visibility-priority` on a header button or an iOS bottom toolbar button.".into(),
                    span: priority.span,
                });
            }
        }
        if let Some(axis) = expanded.iter().find(|a| a.name == "-exact-bar-axis") {
            if let Some(sites) = &mut self.sites {
                sites.bar_axis.get_or_insert(axis.span);
            }
            if !(self.in_header || self.in_bottom_toolbar) || tag != "button" {
                return Err(LowerError {
                    id: "lower-attr-tag",
                    message: "Use `-exact-bar-axis` on a button in an iOS header or bottom toolbar. Remove it elsewhere.".into(),
                    span: axis.span,
                });
            }
        }
        if let (Some(a), Some(sites)) = (
            expanded.iter().find(|a| a.name == "navigationBackDisplay"),
            &mut self.sites,
        ) {
            sites.back_display.get_or_insert(a.span);
        }
        search::check_scopes(tag, self.in_header, expanded)?;
        controls::check_slider_values(kind, expanded)?;
        controls::check_suggestions(tag, kind, expanded)?;
        if let Some(attr) = expanded.iter().find(|a| a.name == "-exact-scroller-style") {
            if tag != "scroll"
                || !matches!(&attr.value, contract_syntax::Expr::Str(value, _) if matches!(value.as_str(), "system" | "overlay"))
            {
                return crate::err(
                    "lower-attr-value",
                    r#"Use `-exact-scroller-style="overlay"` or `-exact-scroller-style="system"` on a `scroll`."#,
                    attr.span,
                );
            }
        }
        crate::overflow::check_clip_margin(tag, expanded)?;
        Ok(())
    }

    /// Refuses children in an element that holds none.
    pub(super) fn check_holds_children(
        &self,
        tag: &str,
        t: &tags::Tag,
        children: &[Node],
    ) -> Result<(), LowerError> {
        let listed = t.node_type == NodeType::Video && children.iter().all(media::is_source);
        if !children.is_empty()
            && t.node_type == NodeType::NativeView
            && !self.cx.declared_views.get(tag).is_some_and(|v| v.slot)
        {
            return err(
                "lower-leaf-children",
                format!("`{tag}` cannot hold children. Add a bare `slot` line under its `view` in module.contract or put the children in a column beside it"),
                children[0].span(),
            );
        }
        if !children.is_empty() && !t.node_type.can_hold_children() && !listed {
            return err(
                "lower-leaf-children",
                format!("`{tag}` cannot hold children"),
                children[0].span(),
            );
        }
        Ok(())
    }
}

/// Refuses a hit slop where the web cannot draw one.
pub(super) fn check_hit_slop(
    tag: &str,
    t: &tags::Tag,
    native_button: bool,
    expanded: &[Attr],
) -> Result<(), LowerError> {
    // The web draws a hit slop as a pseudo-element, which an element the browser replaces
    // cannot have. HTML's `button` can.
    let replaced = matches!(
        t.node_type,
        NodeType::Image
            | NodeType::TextInput
            | NodeType::Control
            | NodeType::Video
            | NodeType::WebView
    );
    if replaced && !native_button {
        if let Some(a) = expanded
            .iter()
            .find(|a| a.name.starts_with("-exact-hit-slop"))
        {
            let name = &a.name;
            let message = if matches!(tag, "input" | "textarea" | "select") {
                format!("`{name}` on `{tag}`: a control has no slop, and a box around it does not pass on the taps in its own. Put the `{tag}` and its title in a `label`, which hands it a tap anywhere inside. iOS passes no tap to a `range`, and Android passes one to a checkbox or a switch only")
            } else {
                format!("`{name}` on `{tag}`: the web draws a slop as a pseudo-element, which a replaced element has none of. Put it on the box or button that holds the `{tag}`")
            };
            return err("lower-hit-slop", message, a.span);
        }
    }
    Ok(())
}

/// Refuses what only the navigation root can say on any other element.
pub(super) fn check_navigation_root(
    tag: &str,
    root: bool,
    expanded: &[Attr],
    span: Span,
) -> Result<(), LowerError> {
    let has = |names: &[&str]| expanded.iter().any(|a| names.contains(&a.name.as_str()));
    // @ref LLP 1038 D8 — only the first root selects navigation; an
    // iframe's `navigate` is its guest's (LLP 1020.002 D2). The history
    // swipe and the ways through history offered are the root's too
    // (LLP 1115.000 D5.5).
    let elsewhere = !root || !has(&["navigationKey"]) || !has(&["navigationBack"]);
    for name in ["navigate", "historyswipe", "navigationHistory"] {
        if (tag != "iframe" || name != "navigate") && has(&[name]) && elsewhere {
            return err(
                "lower-navigate-root",
                format!(
                    "`{name}` belongs to the navigation root (the first root, with navigationKey)"
                ),
                span,
            );
        }
    }
    Ok(())
}

/// Refuses the host's states on a `run` of a paragraph, and an authored name that only
/// lowering writes. `named` are its rows for the children it names.
pub(super) fn check_state_parts(
    run: bool,
    has_state_part: bool,
    expanded: &[Attr],
    named: &[Attr],
) -> Result<(), LowerError> {
    if run && (has_state_part || !named.is_empty()) {
        let host = |a: &&Attr| {
            contract_syntax::state::state_of(&a.name).is_some_and(|(s, _)| {
                matches!(s, "active" | "hover" | "focus-visible" | "has(:active)")
            })
        };
        if let Some(a) = expanded.iter().chain(named).find(host) {
            return err(
                "lower-state-target",
                "a state part on a run inside a paragraph: a run's press, hover and focus are its paragraph's; put the part on the paragraph or make the run a box",
                a.span,
            );
        }
    }
    // The press's absolute opacity is lowering's, from `:active`.
    if let Some(a) = expanded
        .iter()
        .find(|a| a.name == crate::states::PRESS_OPACITY_TO)
    {
        return err(
            "lower-unknown-attr",
            format!("unknown attribute `{}`: the press's opacity is `opacity` in an `:active` part, or `-exact-press-opacity`, a share of the node's own", a.name),
            a.span,
        );
    }
    Ok(())
}

/// Scale sets the resolution of the picture. Applying it as a CSS transform would
/// scale the report a second time and change its origin.
pub(super) fn picture_template(
    attrs: &[Attr],
    children: &[Node],
    span: Span,
    tag: &mut tags::Tag,
) -> Result<Vec<Attr>, LowerError> {
    let mut id = false;
    let mut width = 0.;
    let mut scale = None;
    for attr in attrs {
        match (attr.name.as_str(), &attr.value) {
            ("id", Expr::Str(s, _)) if !id && !s.trim().is_empty() => id = true,
            ("width", Expr::Number(n, _)) if width == 0. && (1.0..=8192.0).contains(n) => width = *n,
            ("scale", Expr::Number(n, _)) if scale.is_none() && matches!(*n, 1.0 | 2.0 | 3.0) => scale = Some(*n as u32),
            _ => return err("lower-attr-value", "Give a share template only a literal id, width in points (1 to 8192) and optional scale (1, 2 or 3). Style its children.", attr.span),
        }
    }
    if !id || width == 0. || children.is_empty() {
        return err(
            "lower-attr-value",
            "Put the report inside `template id=\"report\" width=360 scale=2:`.",
            span,
        );
    }
    if width * f64::from(scale.unwrap_or(1)) > 16384. {
        return err(
            "lower-attr-value",
            "Reduce the template width or scale so the picture is at most 16384 pixels wide.",
            span,
        );
    }
    use exact_kernel_style::PropId::SemanticTag;
    tag.fixed_props = match scale {
        Some(2) => &[(SemanticTag, "template@2x")],
        Some(3) => &[(SemanticTag, "template@3x")],
        _ => &[(SemanticTag, "template")],
    };
    let mut out: Vec<_> = attrs
        .iter()
        .filter(|a| a.name != "scale")
        .cloned()
        .collect();
    for (name, value) in [
        ("position", Expr::Str("absolute".into(), span)),
        ("left", Expr::Number(0., span)),
        ("top", Expr::Number(0., span)),
        ("inert", Expr::Bool(true, span)),
        ("aria-hidden", Expr::Bool(true, span)),
    ] {
        out.push(Attr {
            name: name.into(),
            value,
            span,
            written: IMPLIED,
        });
    }
    Ok(out)
}
