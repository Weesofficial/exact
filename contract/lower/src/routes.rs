//! @ref LLP 1038 D2/D3 — the table and launch slot; paths use ordinary templates.

use super::*;

pub(crate) mod allocation;
pub(crate) mod arrangement;
pub(crate) mod bottom_toolbar;
pub(crate) mod popover;
pub(crate) mod split_items;
pub(crate) mod tab_accessory;

type ExternalRoutePolicy<'a> = (exact_plan::ExternalPolicy, Option<(&'a str, Span)>);
type RoutePolicy<'a> = (
    exact_plan::RenderPolicy,
    exact_plan::ActivatePolicy,
    exact_plan::PaintPolicy,
    exact_plan::ExternalPolicy,
    Option<(&'a str, Span)>,
);

impl Lowerer<'_> {
    pub(super) fn declare_routes(&mut self, file: &File) {
        let Some(routes) = &file.routes else { return };
        let (table_external, table_fallback) = match routes_header_policy(routes) {
            Ok(policy) => policy,
            Err(e) => {
                self.errors.push(e);
                (exact_plan::ExternalPolicy::Link, None)
            }
        };
        let mut ids = Vec::with_capacity(routes.rows.len());
        let mut effective = Vec::with_capacity(routes.rows.len());
        let mut row_fallbacks = Vec::with_capacity(routes.rows.len());
        for row in &routes.rows {
            let id = self.b.route(
                &row.name,
                &row.pattern,
                row.parent.map(|p| exact_plan::RoutesId(p as u32)),
                row.tab,
                row.notfound,
            );
            ids.push(id);
            match route_policy(row, table_external) {
                Ok((render, activate, paint, external, fallback)) => {
                    self.b.set_route_policy(id, render, activate, paint);
                    effective.push(external);
                    row_fallbacks.push(fallback);
                }
                Err(e) => {
                    self.errors.push(e);
                    effective.push(table_external);
                    row_fallbacks.push(None);
                }
            }
            // @ref LLP 1048.000 D2 — the source listing its pages, and its
            // arguments (values, as types checked).
            let pages = row.fields.iter().find(|f| f.name == "pages");
            if let Some(Expr::Call(source, args, _)) = pages.map(|f| &f.value) {
                let args: Vec<Value> = args
                    .iter()
                    .map(|arg| match arg {
                        Expr::Number(n, _) => Value::Number(*n),
                        Expr::Str(s, _) => Value::str(s),
                        Expr::Bool(b, _) => Value::Bool(*b),
                        _ => Value::Unit,
                    })
                    .collect();
                self.b.set_route_pages(id, source, &args);
            }
        }
        let has_restricted = table_external == exact_plan::ExternalPolicy::None
            || effective.contains(&exact_plan::ExternalPolicy::None);
        let table_fb_id = match table_fallback {
            Some((name, span)) if !has_restricted => {
                self.errors.push(LowerError {
                    id: "lower-route-field",
                    message: format!(
                        "`fallback={name}` on `routes` has no effect because no route has `external=none`"
                    ),
                    span,
                });
                None
            }
            Some((name, span)) => match resolve_fallback(name, span, &routes.rows, &effective) {
                Ok(id) => Some(id),
                Err(e) => {
                    self.errors.push(e);
                    None
                }
            },
            None => None,
        };
        for (i, id) in ids.iter().copied().enumerate() {
            let fb = match row_fallbacks[i] {
                Some((name, span)) => {
                    match resolve_fallback(name, span, &routes.rows, &effective) {
                        Ok(fb_id) => Some(fb_id),
                        Err(e) => {
                            self.errors.push(e);
                            None
                        }
                    }
                }
                None if effective[i] == exact_plan::ExternalPolicy::None => table_fb_id,
                None => None,
            };
            if effective[i] != exact_plan::ExternalPolicy::Link || fb.is_some() {
                self.b.set_route_external(id, effective[i], fb);
            }
        }
        // @ref LLP 1116.009 D2 — the `notfound` the compiler writes: the
        // table `contract_types::routes` checked, in the plan.
        if contract_syntax::implicit_notfound(file) {
            let root = routes.rows.iter().position(|r| r.tab).unwrap_or(0);
            let nf = self.b.route(
                "notfound",
                "",
                Some(exact_plan::RoutesId(root as u32)),
                false,
                true,
            );
            if table_external == exact_plan::ExternalPolicy::None {
                self.b.set_route_external(nf, table_external, table_fb_id);
            }
        }
        if table_external != exact_plan::ExternalPolicy::Link || table_fb_id.is_some() {
            self.b.set_routes_external(table_external, table_fb_id);
        }
        // expand inserted this root slot before all authored/lifted states.
        self.b.set_router(self.slots[0]);
    }

    pub(crate) fn path_expr(
        &self,
        args: &[Expr],
        span: Span,
        scope: &Scope,
    ) -> Result<Expr, LowerError> {
        contract_types::routes::expand_path(args, span, scope, &self.types.shapes).map_err(|e| {
            LowerError {
                id: e.id,
                message: e.message,
                span: e.span,
            }
        })
    }
}

/// Table-level external-entry defaults on `routes <slot>` (LLP 1038 D2/D8):
/// `external=link|none` (undeclared `link`) and optional `fallback=<route>`.
fn routes_header_policy(
    routes: &contract_syntax::RoutesDecl,
) -> Result<ExternalRoutePolicy<'_>, LowerError> {
    use exact_plan::ExternalPolicy;
    let mut external = ExternalPolicy::Link;
    let mut fallback = None;
    for field in &routes.fields {
        let word = match &field.value {
            Expr::Ident(word, _) => word.as_str(),
            Expr::None(_) => "none",
            _ => "",
        };
        let refusal = match (field.name.as_str(), word) {
            ("external", "link") => {
                external = ExternalPolicy::Link;
                continue;
            }
            ("external", "none") => {
                external = ExternalPolicy::None;
                continue;
            }
            ("fallback", name) if !name.is_empty() => {
                fallback = Some((name, field.span));
                continue;
            }
            ("external", _) => {
                "`external` is a word: link or none (write `external=none`, not a quoted string)"
                    .to_owned()
            }
            ("fallback", _) => {
                "`fallback` is a route name declared in this `routes` block (write `fallback=name`, not a quoted string)"
                    .to_owned()
            }
            (other, _) => format!(
                "a `routes` header has no field `{other}`: it takes `external=` and `fallback=`"
            ),
        };
        return err("lower-route-field", refusal, field.span);
    }
    Ok((external, fallback))
}

/// Validate a declared `fallback=<route>` target against the route table:
/// must name a non-`notfound`, parameterless route with effective `external=link`.
fn resolve_fallback(
    name: &str,
    span: Span,
    rows: &[contract_syntax::RouteDecl],
    effective: &[exact_plan::ExternalPolicy],
) -> Result<exact_plan::RoutesId, LowerError> {
    let Some(idx) = rows.iter().position(|r| r.name == name) else {
        return err(
            "lower-route-field",
            format!("fallback route `{name}` is not declared in this `routes` block"),
            span,
        );
    };
    let target = &rows[idx];
    if target.notfound {
        return err(
            "lower-route-field",
            "fallback route `notfound` has no literal path; name a declared route".to_owned(),
            span,
        );
    }
    if target.pattern.split('/').any(|s| s.starts_with(':')) {
        return err(
            "lower-route-field",
            format!(
                "fallback route `{name}` has path parameters; an external fallback must be a literal path"
            ),
            span,
        );
    }
    if effective[idx] != exact_plan::ExternalPolicy::Link {
        return err(
            "lower-route-field",
            format!(
                "fallback route `{name}` has `external=none`; an external fallback must admit external entry (`external=link`)"
            ),
            span,
        );
    }
    Ok(exact_plan::RoutesId(idx as u32))
}

/// A route's policy fields (LLP 1048.003 D5, LLP 1038 D2/D8): `render=client|
/// build|cached|request`, undeclared `client`; `activate=idle|never|
/// interaction`, inferred when undeclared; `paint=settled|boot` (LLP 1048.005),
/// undeclared `settled`; `external=link|none` (inherits the `routes` header's
/// default) and optional `fallback=<route>` when `external=none`.
fn route_policy(
    row: &contract_syntax::RouteDecl,
    table_external: exact_plan::ExternalPolicy,
) -> Result<RoutePolicy<'_>, LowerError> {
    use exact_plan::{ActivatePolicy, ExternalPolicy, PaintPolicy, RenderPolicy};
    let mut render = RenderPolicy::Client;
    let mut activate = ActivatePolicy::Inferred;
    let mut paint = PaintPolicy::Settled;
    let mut external = table_external;
    let mut fallback = None;
    for field in &row.fields {
        let word = match &field.value {
            Expr::Ident(word, _) => word.as_str(),
            Expr::None(_) => "none",
            _ => "",
        };
        let refusal = match (field.name.as_str(), word) {
            ("render", "client") => {
                render = RenderPolicy::Client;
                continue;
            }
            ("render", "build") => {
                render = RenderPolicy::Build;
                continue;
            }
            ("render", "cached") => {
                render = RenderPolicy::Cached;
                continue;
            }
            ("render", "request") => {
                render = RenderPolicy::Request;
                continue;
            }
            ("activate", "idle") => {
                activate = ActivatePolicy::Idle;
                continue;
            }
            ("activate", "never") => {
                activate = ActivatePolicy::Never;
                continue;
            }
            ("activate", "interaction") => {
                activate = ActivatePolicy::Interaction;
                continue;
            }
            ("paint", "settled") => {
                paint = PaintPolicy::Settled;
                continue;
            }
            ("paint", "boot") => {
                paint = PaintPolicy::Boot;
                continue;
            }
            ("external", "link") => {
                external = ExternalPolicy::Link;
                continue;
            }
            ("external", "none") => {
                external = ExternalPolicy::None;
                continue;
            }
            ("fallback", name) if !name.is_empty() => {
                fallback = Some((name, field.span));
                continue;
            }
            // Its source call is types' and `declare_routes`'.
            ("pages", _) => continue,
            ("render", _) => "`render` is a word: client, build, cached or request".to_owned(),
            ("activate", _) => "`activate` is a word: idle, never or interaction".to_owned(),
            ("paint", _) => "`paint` is a word: settled or boot".to_owned(),
            ("external", _) => {
                "`external` is a word: link or none (write `external=none`, not a quoted string)"
                    .to_owned()
            }
            ("fallback", _) => {
                "`fallback` is a route name declared in this `routes` block (write `fallback=name`, not a quoted string)"
                    .to_owned()
            }
            (other, _) => format!(
                "a route has no field `{other}`: it takes `render=`, `activate=`, `paint=`, `pages=`, `external=` and `fallback=`"
            ),
        };
        return err(
            "lower-route-field",
            format!("{refusal} (route `{}`)", row.name),
            field.span,
        );
    }
    if let Some((_, span)) = fallback {
        if external != ExternalPolicy::None {
            return err(
                "lower-route-field",
                format!(
                    "`fallback=` applies only to a route with `external=none` (route `{}`)",
                    row.name
                ),
                span,
            );
        }
    }
    // A parameterized route renders at build only the pages `pages=` lists
    // (LLP 1048.000 D2); `pages=` names pages a build or a server renders.
    let listed = row.fields.iter().any(|f| f.name == "pages");
    if render == RenderPolicy::Build
        && !listed
        && row.pattern.split('/').any(|s| s.starts_with(':'))
    {
        return err(
            "lower-route-field",
            format!(
                "route `{}` has parameters, so it renders at build only the pages `pages=source()` lists",
                row.name
            ),
            row.span,
        );
    }
    if listed && render == RenderPolicy::Client {
        return err(
            "lower-route-field",
            format!(
                "route `{}` renders on the client, so it has no pages to list: `pages=` goes with `render=build`, `cached` or `request`",
                row.name
            ),
            row.span,
        );
    }
    // A boot document is sent while a served page waits on its answers; a
    // page made at build, or on the client, waits on nothing a reader sees.
    if paint == PaintPolicy::Boot && !matches!(render, RenderPolicy::Cached | RenderPolicy::Request)
    {
        return err(
            "lower-route-field",
            format!(
                "route `{}` is not rendered per request, so it has no boot document to paint first: `paint=boot` goes with `render=cached` or `request`",
                row.name
            ),
            row.span,
        );
    }
    Ok((render, activate, paint, external, fallback))
}

/// Where an element sits relative to a navigation root (LLP 1038 D6, LLP
/// 1075.003 §3.7). Every host finds a root's routes among its own children
/// and among its linked tabpanels' children, and nowhere else: a route behind a
/// wrapper was ignored, with only a runtime log naming its key (hn-reader
/// F5, shop F9), so the compiler refuses it.
#[derive(Clone, Debug, Default)]
pub(crate) enum NavPlace {
    /// No navigation root encloses it.
    #[default]
    Outside,
    /// A root's child: the tags from the root down and any possible tab links.
    RootChild(Vec<String>, Vec<Expr>),
    /// A child of a root that holds tabs, whose routes are its tabpanels'
    /// children only (LLP 1075.003 §3.7).
    TabbedRootChild(Vec<String>, Vec<Expr>),
    /// A linked tabpanel's child, with the root's tab links.
    PanelChild(Vec<String>, Vec<Expr>),
    /// Deeper inside a root, behind a wrapper, outside any route.
    InRoot(Vec<String>, Vec<Expr>),
    /// A route's own child, through any branch: where its placeholder box goes (LLP 1127 D1); `column` where
    /// the route is a `column`, whose own `row role="toolbar"` is its bottom toolbar (LLP 1123 C11b).
    RouteChild { column: bool },
    /// A route's own child that a `for` repeats: a row, never its placeholder box.
    RouteRow { column: bool },
    /// Deeper inside a route.
    InRoute,
    /// A keyed element's own child outside every navigation root the compiler places, as one that is not the view's
    /// first element: a host may still own its route (LLP 1127 D1), so a placeholder there is taken as a route's own
    /// child, and anything else is outside, as before.
    UnplacedRouteChild,
    /// Such a child that a `for` repeats: a row, never its placeholder box.
    UnplacedRouteRow,
}

/// The refusals of what stands where it cannot, by its place in the checked view: a bottom toolbar and an arrangement.
pub(crate) fn placed(checked: &Checked<'_>, warnings: &mut Vec<LowerError>) -> Vec<LowerError> {
    let mut errors = bottom_toolbar::check(checked, warnings);
    errors.extend(arrangement::check(checked));
    errors
}

/// What a placeholder box is, which every refusal of one ends with, so a repair that follows it compiles (LLP 1127 D1).
const PLACEHOLDER: &str = "A placeholder is a plain box (`box`, `column` or `row`) directly under the stack's root route, outside any `for` inside the route, no popover, and with no `portal` or the literal `portal=\"\"`";

/// @ref LLP 1116.006 D2 — the attribute marking a box as the split's own placeholder, a value the
/// compiler knows (`split_text`): a wide window's split shows it in the detail pane while nothing
/// is selected, and it is no box anywhere else (its `display` is `none`, which the web shell
/// overrides there).
pub(crate) fn split_placeholder(attrs: &[Attr]) -> Option<&Attr> {
    attrs.iter().find(|a| {
        a.name == "navigationSplit" && split_text(&a.value).is_some_and(|s| s == "placeholder")
    })
}

/// `e` without the type a component's typed prop wraps a value it passes in (`use_node.rs`).
pub(crate) fn untyped(e: &Expr) -> &Expr {
    match e {
        Expr::Typed(inner, ..) => untyped(inner),
        e => e,
    }
}

/// `navigationSplit`'s value as text where the compiler knows it, as the prop carries it at run time: a literal, a number
/// as the language writes it, a switch's word, or a template of these with nothing computed in
/// it, through any typed prop's wrapper. Every check of the attribute reads this one answer (LLP 1127 D1).
pub(crate) fn split_text(e: &Expr) -> Option<String> {
    match untyped(e) {
        Expr::Str(s, _) => Some(s.clone()),
        Expr::Number(n, _) => Some(n.to_string()),
        Expr::Bool(b, _) => Some(b.to_string()),
        Expr::Template(parts, _) => parts
            .iter()
            .map(|part| match part {
                contract_syntax::TemplatePart::Text(t) => Some(t.clone()),
                contract_syntax::TemplatePart::Expr(e) => split_text(e),
            })
            .collect(),
        _ => None,
    }
}

/// A string literal's text, or a template's whose every part is literal, as
/// a component's prop can leave one: what the attribute says, whatever the app does.
pub(crate) fn constant_text(e: &Expr) -> Option<String> {
    match e {
        // A literal a component's typed prop passed keeps its type's wrapper (`use_node.rs`)
        Expr::Typed(inner, ..) => constant_text(inner),
        Expr::Str(s, _) => Some(s.clone()),
        Expr::Template(parts, _) => parts
            .iter()
            .map(|part| match part {
                contract_syntax::TemplatePart::Text(t) => Some(t.clone()),
                contract_syntax::TemplatePart::Expr(e) => constant_text(e),
            })
            .collect(),
        _ => None,
    }
}

impl NavPlace {
    /// @ref LLP 1127 D1 — enters a `for`'s body, where a route's own child is a row it repeats, never
    /// the route's placeholder box; gives back the place to restore after the body.
    pub(crate) fn repeat(&mut self) -> Self {
        let row = match &*self {
            NavPlace::RouteChild { column } => NavPlace::RouteRow { column: *column },
            NavPlace::UnplacedRouteChild => NavPlace::UnplacedRouteRow,
            other => other.clone(),
        };
        std::mem::replace(self, row)
    }

    fn is_root(&self, first_root: bool, attrs: &[Attr]) -> bool {
        first_root
            && matches!(self, NavPlace::Outside)
            && attrs.iter().any(|a| a.name == "navigationKey")
    }

    /// @ref LLP 1116 D6, LLP 1115 D5 — the app's first element carrying a
    /// `navigationKey` is the navigation root with or without
    /// `navigationBack`. One that names no Back control is given the empty
    /// name, which no element's `id` carries: every host and the runner
    /// find the root by that attribute, and the platform's Back from a
    /// route is then the root's `navigate`, else the router's own `back`.
    pub(crate) fn unnamed(
        &self,
        first_root: bool,
        attrs: &[Attr],
        span: Span,
    ) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        (self.is_root(first_root, attrs) && !has("navigationBack")).then(|| {
            let mut attrs = attrs.to_vec();
            attrs.push(Attr {
                name: "navigationBack".into(),
                value: Expr::Str(String::new(), span),
                span,
                written: crate::IMPLIED,
            });
            attrs
        })
    }

    /// @ref LLP 1116.007 D5 — a route whose scroll is a grouped list is on
    /// the grouped page's ground (the metric `grouped-page-ground`), bar to
    /// bottom edge: on iOS the role `-exact-grouped-background`, as a
    /// hand-built `UITableViewController`'s screen is, so what sits between
    /// the `header` and the list (a segmented switcher, a summary) is on the
    /// list's grey, not the page's white; on the web the page's own ground,
    /// on which the list's cards stand. The row is the compiler's, set and
    /// not written (LLP 1115.000 D2), and pushed before the author's, so a
    /// `background-color` on the route (or its class) wins; a box between
    /// the header and the list paints its own, over it. Each host resolves
    /// the role its own way (`systemGroupedBackground` on iOS). `None` where
    /// this is no route, or the route's scroll is anything else or cannot be
    /// told.
    pub(crate) fn grouped_page(
        &self,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
    ) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        if !self.is_route(attrs)
            || has("background-color")
            || !scrolls_a_grouped_list(tag, attrs, children)
        {
            return None;
        }
        let role = Attr {
            name: "background-color".into(),
            value: Expr::Str(crate::metrics::grouped("page-ground"), span),
            span,
            written: crate::IMPLIED,
        };
        Some([&[role][..], attrs].concat())
    }

    /// @ref LLP 1116.009 D3 — a sheet is never transparent: a route that
    /// `navigationPresentation="modal"` presents is on the page's own ground,
    /// `-exact-background`, unless its author said otherwise. A hand-built
    /// UIKit sheet is never see-through: it has the system background, or
    /// below its large detent UIKit's glass, to which the iOS host leaves
    /// this ground (LLP 1141.001 D3); a web or Mac host
    /// keeps the covered route in view, so a form whose author wrote no
    /// background was see-through there (the bake-off's habit-tracker, rounds
    /// 10 and 11). The row is the compiler's, set and not written (LLP
    /// 1115.000 D2) and pushed before the author's, as `grouped_page`'s is,
    /// so a `background-color` on the route (or its class) wins; and it runs
    /// after it, so a sheet that scrolls a grouped list is on that grey. A
    /// presentation that is computed is not told, and `None` is a route that
    /// is not a sheet, or already says its ground.
    pub(crate) fn sheet_page(&self, attrs: &[Attr], span: Span) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        let route = self.is_route(attrs);
        let modal = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationPresentation");
        if !route
            || has("background-color")
            || !matches!(modal.map(|a| &a.value), Some(Expr::Str(s, _)) if s == "modal")
        {
            return None;
        }
        let role = Attr {
            name: "background-color".into(),
            value: Expr::Str("-exact-background".into(), span),
            span,
            written: crate::IMPLIED,
        };
        Some([&[role][..], attrs].concat())
    }

    /// Whether an element here with `attrs` is a route: a child of the
    /// navigation root or of a linked `role="tabpanel"` in it, with a `navigationKey`.
    pub(crate) fn is_route(&self, attrs: &[Attr]) -> bool {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        matches!(self, NavPlace::RootChild(..) | NavPlace::PanelChild(..))
            && has("navigationKey")
            && !has("navigationBack")
    }

    /// @ref LLP 1075.003 §9.17 — `navigationTabAccessory` is the navigation
    /// root's tablist's word: on anything else no host reads it, and the
    /// accessory the author meant never shows.
    fn check_accessory_place(&self, tag: &str, attrs: &[Attr]) -> Result<(), LowerError> {
        let Some(a) = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationTabAccessory")
        else {
            return Ok(());
        };
        let tablist = match attrs
            .iter()
            .rev()
            .find(|a| a.name == "role")
            .map(|a| &a.value)
        {
            Some(Expr::Str(role, _)) => role == "tablist",
            Some(_) => true,
            None => false,
        };
        let on = if !tablist {
            format!("a `{tag}` that is not a `role=\"tablist\"`")
        } else {
            match self {
                NavPlace::Outside | NavPlace::UnplacedRouteChild | NavPlace::UnplacedRouteRow => {
                    "a tablist outside every navigation root".into()
                }
                NavPlace::RouteChild { .. } | NavPlace::RouteRow { .. } | NavPlace::InRoute => {
                    "a tablist inside a route".into()
                }
                _ => return Ok(()),
            }
        };
        err(
            "lower-tab-accessory",
            format!("`navigationTabAccessory` is on {on}, where no host reads it, so no accessory shows. It belongs on the navigation root's tablist, the one whose tabs name the root's tab panels, which iOS 26 and later show as a tab bar with this accessory: move it there (docs/recipes/mini-player.md)"),
            a.span,
        )
    }

    /// The place of `tag`'s children, or the refusal of a route `tag` that
    /// no host would find here.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enter(
        &self,
        first_root: bool,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
        boxed: bool,
    ) -> Result<NavPlace, LowerError> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        let path = |p: &[String]| [p, &[tag.to_string()]].concat();
        let root = self.is_root(first_root, attrs);
        self.check_accessory_place(tag, attrs)?;
        split_items::check(self, tag, attrs, self.is_route(attrs))?;
        if has("navigationKey") && has("navigationBack") && !root {
            return err(
                "lower-route-place",
                "`navigationKey` with `navigationBack` marks a navigation root, which must be the app view's first element, outside any wrapper, branch or existing navigation root. Move the pair onto that first element and put the keyed screens directly inside it or its linked tabpanels (docs/recipes/navigation-stack.md)",
                attrs.iter().find(|a| a.name == "navigationBack").unwrap().span,
            );
        }
        // @ref LLP 1127 §7 — an inspector is a sheet a wide split shows beside its
        // detail, so it is said on a sheet route.
        if let Some(a) = attrs.iter().rev().find(|a| a.name == "navigationInspector") {
            // A bound presentation may be a sheet; a literal one must be.
            let sheet = match attrs
                .iter()
                .rev()
                .find(|a| a.name == "navigationPresentation")
                .map(|a| &a.value)
            {
                Some(Expr::Str(word, _)) => word == "modal",
                Some(_) => true,
                None => false,
            };
            if !self.is_route(attrs) || !sheet {
                return err(
                    "lower-attr-value",
                    "`navigationInspector` belongs on a sheet route (a route with `navigationPresentation=\"modal\"`): an expanded split on iOS, a wide web split, or macOS shows that sheet as a trailing inspector column",
                    a.span,
                );
            }
        }
        // @ref LLP 1115.000 D5.2 — the bar is each route's, so `navigationBar`
        // is a route's word: on the root or on a box inside a screen no host
        // reads it, and the screen would keep the bar it meant to drop.
        if has("navigationBar") && (!has("navigationKey") || has("navigationBack")) {
            let on = if has("navigationKey") {
                "the navigation root"
            } else {
                "an element with no `navigationKey`"
            };
            return err(
                "lower-route-bar",
                format!("`navigationBar` is on {on}, where no host reads it: it belongs to a route (an element with a `navigationKey`, a child of the navigation root or of a linked `role=\"tabpanel\"` in it) and says whether that one screen shows the platform's navigation bar. Move it onto each route that draws its own chrome (docs/recipes/navigation-stack.md)"),
                attrs
                    .iter()
                    .find(|a| a.name == "navigationBar")
                    .map_or(span, |a| a.span),
            );
        }
        // Only a route is presented. gradebook (bake-off round 34) wrote
        // `navigationPresentation="modal"` on the root of a form component
        // its stack drew with no `navigationKey`: every host drew the form
        // in place, and on iOS its header sat under the status bar, where
        // Save and Cancel got no touches.
        if let Some(a) = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationPresentation")
            .filter(|a| {
                !has("navigationKey") && !matches!(&a.value, Expr::Str(s, _) if s.is_empty())
            })
        {
            return err(
                "lower-route-place",
                format!("`navigationPresentation` is on a `{tag}` with no `navigationKey`, which is no route, so no host presents it: it is drawn in place, and on iOS what it draws at the screen's top sits under the status bar, where its buttons get no touches. A sheet is a route: write `navigationKey` (the entry's id, `${{e.id}}`) and `navigationPresentation` on the stack's child that draws this; or pass the id into this component and write `navigationKey` here beside it (docs/recipes/edit-sheet.md)"),
                a.span,
            );
        }
        popover::check(attrs, self.is_route(attrs))?;
        allocation::check(attrs, self.is_route(attrs))?;
        // Full-size content under platform chrome: macOS popover/root (LLP 1123 D7, D16) and Android/painted modal sheet (LLP 1115.001 D10)
        if let Some(a) = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationFullSizeContent")
        {
            if !self.is_route(attrs) {
                return err(
                    "lower-attr-value",
                    "`navigationFullSizeContent` is read only on a route (an element with a `navigationKey`): on a macOS popover route, whether its content runs under the popover's arrow; on the macOS window's root route, whether the window's content runs under its title bar; on an Android modal route, whether a full-height sheet runs behind the status bar; elsewhere no host reads it",
                    a.span,
                );
            }
        }
        // A sheet opens at, and a route may hold it at, one of its own heights, which its route
        // says; a list the compiler cannot read is given the benefit of the doubt (iOS journals
        // a miss).
        for (name, what, dialogs) in [
            (
                "navigationInitialDetent",
                "the height its sheet opens at",
                true,
            ),
            (
                "navigationSelectedDetent",
                "the height its sheet is at",
                false,
            ),
            (
                "navigationUndimmedDetent",
                "the tallest height at which its sheet leaves the screen under it live",
                false,
            ),
        ] {
            let Some(a) = attrs.iter().rev().find(|a| a.name == name) else {
                continue;
            };
            if !(self.is_route(attrs) || dialogs && tag == "dialog") {
                let on = if dialogs {
                    "a route or a dialog"
                } else {
                    "a route"
                };
                return err(
                    "lower-attr-value",
                    format!("`{name}` is read only on {on}. A route is an element with a `navigationKey` in the navigation stack. Write the detent attributes on the element that presents the sheet"),
                    a.span,
                );
            }
            // Empty, as `navigationDetent=""` is, it is unsaid
            if matches!(&a.value, Expr::Str(word, _) if !word.is_empty() && !crate::vocab::detent_word(word))
            {
                return err(
                    "lower-attr-value",
                    format!("`{name}` takes one word of the sheet's `navigationDetent`, {what}"),
                    a.span,
                );
            }
            let detents = attrs.iter().rev().find(|a| a.name == "navigationDetent");
            let default = if tag == "dialog" {
                "fit-content"
            } else {
                "large"
            };
            let heights = match detents.map(|a| &a.value) {
                Some(Expr::Str(s, _)) if !s.trim().is_empty() => Some((s.as_str(), true)),
                Some(Expr::Str(..)) | None => Some((default, false)),
                Some(_) => None,
            };
            if let (Expr::Str(word, _), Some((heights, written))) = (&a.value, heights) {
                if !word.is_empty() && !heights.split(' ').any(|w| w == word) {
                    let said = if written {
                        format!("`navigationDetent=\"{heights}\"`")
                    } else {
                        format!("`{default}` alone, as the sheet says no `navigationDetent`")
                    };
                    return err(
                        "lower-attr-value",
                        format!("`{name}=\"{word}\"` is not one of this sheet's heights, {said}; it names {what}"),
                        a.span,
                    );
                }
            }
        }
        if matches!(self, NavPlace::PanelChild(..)) && self.is_route(attrs) {
            if let Some(a) = attrs.iter().find(|a| {
                a.name == "navigationSplit"
                    && !split_text(&a.value).as_deref().is_some_and(|w| {
                        matches!(w, "split" | "none")
                            || exact_kernel::props::split_width(w).is_some()
                    })
            }) {
                // A placeholder written on the route is told where the box goes, as off a tab
                let placeholder = if split_text(&a.value).as_deref() == Some("placeholder") {
                    format!(" `\"placeholder\"` marks a box, not a route, which it would hide. {PLACEHOLDER}")
                } else {
                    String::new()
                };
                return err("lower-tab-split", format!("a tab is a split or a stack by construction: write the literal \"split\", \"none\", or a width in px (for example, \"320\") for `navigationSplit`, or leave it out. To offer both, declare two tabs or two routes.{placeholder}"), a.span);
            }
        }
        // @ref LLP 1127 D12 — what a split shows again after a compact Back is one of two words, in a computed
        // value's arms too
        if let Some(a) = attrs.iter().find(|a| a.name == "navigationSplitRestore") {
            for leaf in contract_checking::value_leaves(&a.value) {
                if let Expr::Str(word, at) = leaf {
                    if word != "auto" && word != "none" {
                        let at = if matches!(untyped(&a.value), Expr::Str(..)) {
                            a.span
                        } else {
                            *at
                        };
                        return err("lower-attr-value", format!("`navigationSplitRestore=\"{word}\"` is not a value: it takes \"auto\", the platform's (on iOS the detail a Back to the list at a compact width left shows again when the split widens), or \"none\", the empty detail (`contract vocab navigationSplitRestore`)"), at);
                    }
                }
            }
        }
        // @ref LLP 1116.006 D2 — the split's placeholder is a plain box, the root route's own child; a
        // route marked so would never show.
        if let Some(a) = split_placeholder(attrs).filter(|_| has("navigationKey")) {
            return err(
                "lower-attr-value",
                format!("`navigationSplit=\"placeholder\"` marks a plain box that is the stack's root route's own child, which a wide window shows in the detail pane while nothing is selected; on a route, or on the navigation root, it would hide it. {PLACEHOLDER} (docs/recipes/navigation-stack.md)"),
                a.span,
            );
        }
        // @ref LLP 1127 D1 — off a route a computed `navigationSplit` is refused, since it could be a
        // placeholder the compiler cannot place; a literal one there warns, as on the navigation root.
        // Any keyed element passes: a navigation root that is not the view's first element is placed
        // `Outside` here, and the hosts still read its routes. A native view's is its own attribute check's
        // (`lower-native-attr`), which says what its box takes.
        let split = attrs
            .iter()
            .find(|a| a.name == "navigationSplit")
            .filter(|_| !crate::native::is_module_tag(tag));
        if let Some(a) = split.filter(|a| !has("navigationKey") && split_text(&a.value).is_none()) {
            return err(
                "lower-navigation-split",
                format!("off a stack's root route, `navigationSplit` is only the literal \"placeholder\" on a box, which the split shows over the detail pane; a computed value here is no placeholder the compiler can place. Write the stack's setting on its root route, a computed width as text computed in that route's scope, a whole number of px from 1 to 999999 in ASCII digits with no leading zero (``navigationSplit=`${{width}}` ``; a tab's first route takes only the literal \"split\" or \"none\"), or render a separate box under an `if` with the literal `navigationSplit=\"placeholder\"`; where the view has no stack, leave the attribute out (`contract vocab navigationSplit` says where each host splits). {PLACEHOLDER}"),
                a.span,
            );
        }
        if let Some(a) = split_placeholder(attrs).filter(|_| !crate::native::is_module_tag(tag)) {
            if !boxed {
                return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` marks a box, the detail pane's content while nothing is selected; no host shows a `{tag}` there. {PLACEHOLDER}"),
                    a.span,
                );
            }
            // @ref LLP 1127 D1 — the placeholder is a plain box the split shows: a dialog or a popover shows only
            // when opened, a header is a route's bar, and a portal moves it where the split cannot lay it out (an
            // empty one moves nothing)
            let popover = attrs
                .iter()
                .any(|a| a.name == "popover" && !matches!(untyped(&a.value), Expr::None(_)));
            if !matches!(tag, "box" | "view" | "column" | "row") || popover {
                return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` marks the box the split shows while nothing is selected, which only a plain box can be: a `dialog` or a popover shows only when opened, and a header is its route's bar. {PLACEHOLDER}"),
                    a.span,
                );
            }
            if let Some(p) = attrs.iter().find(|a| {
                a.name == "portal" && constant_text(&a.value).is_none_or(|s| !s.is_empty())
            }) {
                return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` marks a box the split lays out over the detail pane from its route; a `portal` moves it elsewhere, where the split cannot place it. {PLACEHOLDER}"),
                    p.span,
                );
            }
            match self {
                NavPlace::RouteChild { .. } | NavPlace::UnplacedRouteChild => {}
                NavPlace::RouteRow { .. } | NavPlace::UnplacedRouteRow => return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` is on a box a `for` inside the route repeats; the split shows one box over the detail pane, the route's own child, and a list mounts the rows a `for` makes where the split cannot lay them out. {PLACEHOLDER}"),
                    a.span,
                ),
                NavPlace::InRoute => return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` is on a box inside another box of its route; the split lays it out over the detail pane only as the route's own child. {PLACEHOLDER}"),
                    a.span,
                ),
                _ => return err(
                    "lower-navigation-split",
                    format!("`navigationSplit=\"placeholder\"` is on a box that is no route's own child the compiler can find (outside every route, or inside another box of a route a host keeps), so no split shows it: it is the detail pane's content while nothing is selected. {PLACEHOLDER}"),
                    a.span,
                ),
            }
        }
        if root {
            let path = vec![tag.to_string()];
            let (tabs, tabbed) = linked_tabs(children);
            return Ok(if tabbed {
                NavPlace::TabbedRootChild(path, tabs)
            } else {
                NavPlace::RootChild(path, tabs)
            });
        }
        if has("navigationKey") {
            let shown = match self {
                NavPlace::InRoot(p, _) => p.join(" > "),
                // @ref LLP 1116.020 D2 — round 18's contacts took its add sheet out of the tab's
                // stack and drew it beside the tabs: no host presented it, and its header sat
                // under the status bar with Save and Cancel dead.
                NavPlace::TabbedRootChild(..) => {
                    let modal = attrs.iter().rev().find(|a| a.name == "navigationPresentation");
                    let sheet = if modal.is_some() {
                        " (a `navigationPresentation=\"modal\"` here is no sheet: it is drawn over the page, its header under the status bar)"
                    } else {
                        ""
                    };
                    return err(
                        "lower-route-place",
                        format!("this `{tag}` has a `navigationKey` beside the root's tabpanels; with tabs every host finds routes only among a tabpanel's children, so this one is never a route{sheet}. Render it in the tab's stack, in the panel's `for e in t.stack` with the other routes and not filtered out of it: a modal route there is presented as a sheet over the tabs (docs/contract-for-agents.md, \"Tabs and stacks\")"),
                        modal.map_or(span, |a| a.span),
                    );
                }
                NavPlace::RouteChild { .. } | NavPlace::RouteRow { .. } | NavPlace::InRoute => {
                    return err(
                        "lower-route-place",
                        format!("this `{tag}` has a `navigationKey` inside another route; a route is a child of the navigation root or of a linked `role=\"tabpanel\"` in it, never of a route, so no host would show it"),
                        span,
                    )
                }
                NavPlace::Outside | NavPlace::UnplacedRouteChild | NavPlace::UnplacedRouteRow => {
                    return Ok(NavPlace::UnplacedRouteChild)
                }
                _ => {
                    check_scroll(tag, attrs, children)?;
                    return Ok(NavPlace::RouteChild { column: tag == "column" });
                }
            };
            return err(
                "lower-route-place",
                format!("this `{tag}` has a `navigationKey` but sits at `{shown} > {tag}`; the hosts find a route only as a child of the navigation root (the app view's first element, carrying `navigationKey`) or of a linked `role=\"tabpanel\"` in it, so this one is never shown. Put the route directly in the root or a linked panel; move any wrapper's layout onto the route or inside it (docs/contract-for-agents.md, \"Tabs and stacks\")"),
                span,
            );
        }
        // A computed role or link may name a tabpanel; a literal mismatch cannot.
        let panel = attrs
            .iter()
            .rev()
            .find(|a| a.name == "role")
            .is_some_and(|a| match &a.value {
                Expr::Str(v, _) => v == "tabpanel",
                _ => true,
            });
        Ok(match self {
            NavPlace::RootChild(p, tabs)
            | NavPlace::TabbedRootChild(p, tabs)
            | NavPlace::PanelChild(p, tabs)
            | NavPlace::InRoot(p, tabs) => {
                let id = attrs.iter().rev().find(|a| a.name == "id");
                if panel && id.is_some_and(|a| tabs.iter().any(|tab| may_name(tab, &a.value))) {
                    NavPlace::PanelChild(path(p), tabs.clone())
                } else {
                    NavPlace::InRoot(path(p), tabs.clone())
                }
            }
            NavPlace::RouteChild { .. } | NavPlace::RouteRow { .. } => NavPlace::InRoute,
            NavPlace::UnplacedRouteChild | NavPlace::UnplacedRouteRow => NavPlace::Outside,
            other => other.clone(),
        })
    }
}

/// Possible links from the first linked tablist, as hosts discover it.
/// Computed roles allow panel routes without ruling out root-child routes.
fn linked_tabs(children: &[Node]) -> (Vec<Expr>, bool) {
    struct Name<'a> {
        value: &'a Expr,
        literal_role: bool,
        unconditional: bool,
    }
    struct List<'a> {
        literal_role: bool,
        unconditional: bool,
        controls: Vec<Name<'a>>,
    }
    let (mut lists, mut panels): (Vec<List<'_>>, Vec<Name<'_>>) = (Vec::new(), Vec::new());
    let mut stack: Vec<_> = children
        .iter()
        .rev()
        .map(|n| (n, None::<usize>, true))
        .collect();
    while let Some((node, in_list, unconditional)) = stack.pop() {
        match node {
            Node::Element {
                attrs, children, ..
            } => {
                if attrs.iter().any(|a| a.name == "navigationKey") {
                    continue;
                }
                let value = |name| {
                    attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == name)
                        .map(|a| &a.value)
                };
                let role = value("role");
                let may_be = |word| {
                    role.is_some_and(|role| match role {
                        Expr::Str(r, _) => r == word,
                        _ => true,
                    })
                };
                let literal_role = matches!(role, Some(Expr::Str(..)));
                if let Some(index) = in_list.filter(|_| may_be("tab")) {
                    if let Some(value) = value("aria-controls") {
                        lists[index].controls.push(Name {
                            value,
                            literal_role,
                            unconditional,
                        });
                    }
                }
                if may_be("tabpanel") {
                    if let Some(value) = value("id") {
                        panels.push(Name {
                            value,
                            literal_role,
                            unconditional,
                        });
                    }
                }
                let list = may_be("tablist").then(|| {
                    let index = lists.len();
                    lists.push(List {
                        literal_role,
                        unconditional,
                        controls: Vec::new(),
                    });
                    index
                });
                stack.extend(children.iter().rev().map(|n| (n, list, unconditional)));
            }
            Node::When {
                then, otherwise, ..
            } => {
                stack.extend(
                    then.iter()
                        .chain(otherwise)
                        .rev()
                        .map(|n| (n, in_list, false)),
                );
            }
            Node::Each { body, .. } => {
                stack.extend(body.iter().rev().map(|n| (n, in_list, false)));
            }
            Node::Match { some, none, .. } => {
                stack.extend(some.1.iter().chain(none).rev().map(|n| (n, in_list, false)));
            }
            Node::Use { .. } | Node::Children { .. } => {}
        }
    }
    let (mut controls, mut tabbed) = (Vec::new(), false);
    for list in lists {
        let mut selected = false;
        for control in list.controls {
            for panel in &panels {
                if !may_name(control.value, panel.value) {
                    continue;
                }
                controls.push(control.value.clone());
                let literal_roles = list.literal_role && control.literal_role && panel.literal_role;
                tabbed |= literal_roles;
                selected |= literal_roles
                    && list.unconditional
                    && control.unconditional
                    && panel.unconditional
                    && matches!((control.value, panel.value), (Expr::Str(..), Expr::Str(..)));
            }
        }
        // A later list can own the stack only while an earlier one's links are uncertain.
        if selected {
            break;
        }
    }
    (controls, tabbed)
}

/// The first linked tablist that some branch leaves out of a tabbed root's
/// `children`, when none is on every path: one under an `if` or `match` whose
/// other arm has none, or under a `for` (LLP 1156.006.000 D1). A host finds the
/// panels through the tablist, so while it is out of the tree the root has no
/// tabs. `None` where a tablist is always there, or might be (a computed role).
pub(crate) fn tablist_left_out(children: &[Node]) -> Option<Span> {
    if !linked_tabs(children).1 || always_has_tablist(children) {
        return None;
    }
    conditional_tablist(children, false)
}

/// Whether `attrs` may make a tablist that names panels in `children`, and
/// whether its role is written out.
fn names_panels(attrs: &[Attr], children: &[Node]) -> Option<bool> {
    let literal = match attrs
        .iter()
        .rev()
        .find(|a| a.name == "role")
        .map(|a| &a.value)?
    {
        Expr::Str(role, _) if role == "tablist" => true,
        Expr::Str(..) => return None,
        _ => false,
    };
    Node::walk(children)
        .any(|n| matches!(n, Node::Element { attrs, .. } if attrs.iter().any(|a| a.name == "aria-controls")))
        .then_some(literal)
}

fn always_has_tablist(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element {
            attrs, children, ..
        } => {
            !attrs.iter().any(|a| a.name == "navigationKey")
                && (names_panels(attrs, children).is_some() || always_has_tablist(children))
        }
        Node::When {
            then, otherwise, ..
        } => always_has_tablist(then) && always_has_tablist(otherwise),
        Node::Match { some, none, .. } => always_has_tablist(&some.1) && always_has_tablist(none),
        Node::Each { .. } | Node::Use { .. } | Node::Children { .. } => false,
    })
}

fn conditional_tablist(nodes: &[Node], conditional: bool) -> Option<Span> {
    nodes.iter().find_map(|node| match node {
        Node::Element {
            attrs,
            children,
            span,
            ..
        } => {
            if attrs.iter().any(|a| a.name == "navigationKey") {
                None
            } else if names_panels(attrs, children) == Some(true) {
                conditional.then_some(*span)
            } else {
                conditional_tablist(children, conditional)
            }
        }
        Node::When {
            then, otherwise, ..
        } => conditional_tablist(then, true).or_else(|| conditional_tablist(otherwise, true)),
        Node::Match { some, none, .. } => {
            conditional_tablist(&some.1, true).or_else(|| conditional_tablist(none, true))
        }
        Node::Each { body, .. } => conditional_tablist(body, true),
        Node::Use { .. } | Node::Children { .. } => None,
    })
}

fn may_name(control: &Expr, panel: &Expr) -> bool {
    match (control, panel) {
        (Expr::Str(a, _), Expr::Str(b, _)) => a == b,
        _ => true,
    }
}

/// A route's literal `navigationScroll` names its content scroller by HTML
/// id (LLP 1075.003 §3.5), resolved inside the route as `navigationBack` is.
/// Refused only where that provably fails: no element of the route can carry
/// the id, or every one that does is a plain box that never scrolls on y.
/// Anything the compiler cannot see through — a computed id or overflow, a
/// class, an unexpanded use — is given the benefit.
fn check_scroll(tag: &str, attrs: &[Attr], children: &[Node]) -> Result<(), LowerError> {
    let Some(named) = attrs.iter().rev().find(|a| a.name == "navigationScroll") else {
        return Ok(());
    };
    let Expr::Str(name, _) = &named.value else {
        return Ok(());
    };
    if name.is_empty() {
        return Ok(());
    }
    let mut carriers: Vec<(&str, &[Attr])> = Vec::new();
    let mut doubt = false;
    // The route itself is inside the route, as the hosts resolve it.
    let mut elements = vec![(tag, attrs)];
    let mut stack: Vec<&Node> = children.iter().collect();
    while let Some(node) = stack.pop() {
        match node {
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                elements.push((tag, attrs));
                stack.extend(children);
            }
            Node::When {
                then, otherwise, ..
            } => stack.extend(then.iter().chain(otherwise)),
            Node::Each { body, .. } => stack.extend(body),
            Node::Match { some, none, .. } => stack.extend(some.1.iter().chain(none)),
            Node::Use { .. } | Node::Children { .. } => doubt = true,
        }
    }
    for (tag, attrs) in elements {
        match attrs
            .iter()
            .rev()
            .find(|a| a.name == "id")
            .map(|a| &a.value)
        {
            Some(Expr::Str(id, _)) if id == name => carriers.push((tag, attrs)),
            Some(Expr::Str(..)) | None => {}
            Some(_) => doubt = true,
        }
    }
    if carriers.is_empty() && !doubt {
        return err(
            "lower-route-scroll",
            format!("this route's `navigationScroll=\"{name}\"` names no element: nothing in the route has `id=\"{name}\"`, so no host finds its content scroller (on iOS the large title stays still and nothing scrolls under the bar). Give the route's scroller, a `scroll` or `list` right after its `header`, `id=\"{name}\"`, or remove `navigationScroll` (docs/contract-for-agents.md, \"Routes and web documents\")"),
            named.span,
        );
    }
    match carriers.as_slice() {
        // A computed id elsewhere may name a scroller in another branch.
        [(tag, attrs), ..] if !doubt && carriers.iter().all(|(t, a)| still_on_y(t, a)) => err(
            "lower-route-scroll",
            format!("this route's `navigationScroll=\"{name}\"` names a `{tag}` that never scrolls on y: its overflow-y is visible or hidden, so it grows with or clips its content and the host has no scroller to follow (on iOS the large title stays still). Make `id=\"{name}\"` a `scroll` or `list` with `flex=1 min-height=0`, or give it `overflow-y=\"auto\"` and a bounded height (docs/contract-for-agents.md, \"Routes and web documents\")"),
            attrs.iter().find(|a| a.name == "id").map_or(named.span, |a| a.span),
        ),
        _ => Ok(()),
    }
}

/// The tags that are plain boxes: they scroll only where an `overflow` row says so.
const PLAIN: &[&str] = &[
    "view", "box", "column", "row", "main", "header", "nav", "section", "footer", "article",
    "aside",
];

/// Whether a box provably never scrolls on y: a plain box, or a `scroll` or
/// `list` (whose block axis scrolls unless a row says otherwise), whose
/// literal overflow rows leave y visible or hidden, CSS's computation
/// included (a visible y beside a non-visible x computes to auto). A class,
/// a style or a computed row may say otherwise, so they are doubt.
fn still_on_y(tag: &str, attrs: &[Attr]) -> bool {
    let scrolls = matches!(tag, "scroll" | "list");
    if !scrolls && !PLAIN.contains(&tag) {
        return false;
    }
    let doubt = |a: &Attr| {
        matches!(a.name.as_str(), "class" | "className" | "style") || a.name.starts_with("ua:")
    };
    if attrs.iter().any(doubt) {
        return false;
    }
    let y = if scrolls { "scroll" } else { "visible" };
    crate::overflow::Overflow::of(attrs, y).scrolls_y() == Some(false)
}

/// Whether a route's content scroller is a grouped list (`list
/// appearance="auto"`, `listStyle` `inset-grouped` or `grouped`: the two that
/// draw the grouped grey), resolved as the hosts resolve it (LLP 1115.000
/// D11.1): the element a literal `navigationScroll` names by `id`, else the
/// shallowest one that scrolls on y, eight levels down at most, in tree
/// order at each depth. False where the compiler cannot tell (a computed
/// name or id, a class or a computed row on a box that may scroll): the
/// platform's default is then not supplied, as a doubt is never the author's
/// loss.
fn scrolls_a_grouped_list(tag: &str, attrs: &[Attr], children: &[Node]) -> bool {
    type El<'a> = (&'a str, &'a [Attr], &'a [Node]);
    // The elements `nodes` hold, through `if`, `for` and `match` but not
    // through an element, in order.
    fn level<'a>(nodes: &'a [Node], out: &mut Vec<El<'a>>) {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => out.push((tag, attrs, children)),
                Node::Use { .. } => {}
                node => {
                    for list in node.child_lists() {
                        level(list, out);
                    }
                }
            }
        }
    }
    let grouped = |(tag, attrs, _): &El| {
        matches!(
            crate::grouped::style(tag, attrs),
            Ok(Some("inset-grouped" | "grouped"))
        )
    };
    let named = attrs.iter().rev().find(|a| a.name == "navigationScroll");
    let named = match named.map(|a| &a.value) {
        None => None,
        Some(Expr::Str(name, _)) if name.is_empty() => None,
        Some(Expr::Str(name, _)) => Some(name),
        Some(_) => return false,
    };
    if let Some(name) = named {
        // Every element of the route: the carriers of the id must all be
        // grouped lists, and a computed id may name another.
        let (mut carriers, mut all, mut stack) = (Vec::new(), Vec::new(), Vec::new());
        level(children, &mut stack);
        while let Some(el) = stack.pop() {
            all.push(el);
            level(el.2, &mut stack);
        }
        for el in all {
            match el.1.iter().rev().find(|a| a.name == "id").map(|a| &a.value) {
                Some(Expr::Str(id, _)) if id == name => carriers.push(el),
                Some(Expr::Str(..)) | None => {}
                Some(_) => return false,
            }
        }
        return !carriers.is_empty() && carriers.iter().all(grouped);
    }
    // The route itself comes first, as the hosts' search starts at it.
    let mut row: Vec<El> = vec![(tag, attrs, children)];
    for _ in 0..8 {
        for el in &row {
            match scrolls_y(el.0, el.1) {
                Some(false) => {}
                Some(true) => return grouped(el),
                None => return false,
            }
        }
        let mut next = Vec::new();
        for el in &row {
            level(el.2, &mut next);
        }
        if next.is_empty() {
            break;
        }
        row = next;
    }
    false
}

/// Whether a box scrolls on y by its literal rows, `None` where a class, a
/// style or a computed row may say otherwise: a `scroll` or `list` unless an
/// overflow row stills it, a plain box only by `overflow` `auto` or `scroll`.
fn scrolls_y(tag: &str, attrs: &[Attr]) -> Option<bool> {
    let scroller = matches!(tag, "scroll" | "list");
    if !scroller && !PLAIN.contains(&tag) {
        return Some(false);
    }
    for a in attrs {
        match a.name.as_str() {
            "class" | "style" => return None,
            "flex-direction" if scroller => return None,
            name if name.starts_with("ua:") => return None,
            _ => {}
        }
    }
    let y = if scroller { "scroll" } else { "visible" };
    crate::overflow::Overflow::of(attrs, y).scrolls_y()
}
