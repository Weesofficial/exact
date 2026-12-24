//! Canonical compile-time `assert` bytecode lowering (`LLP 1223.002` D1).
//!
//! Compiles top-level pure `assert` expressions through the single canonical
//! `contract_lower::expr::compile` pipeline into a throwaway in-memory `Plan`
//! executed by `exact-core-eval`, preserving exact IEEE-754, UTF-16, and stdlib
//! parity (`P11`) while emitting `0 B` into the shipped `Plan` (`P9`).

use crate::{
    compiler_identity, components, root_names, routes, sharing, LowerError, Lowerer, Profile,
};
use contract_syntax::Span;
use contract_types::{Checked, Scope};
use exact_plan::builder::PlanBuilder;
use exact_plan::{Code, Plan};
use std::collections::BTreeMap;

/// One compiled pure `assert` item inside the throwaway assertion `Plan`.
#[derive(Debug, Clone, Copy)]
pub struct AssertItem {
    /// Authored span of the `assert` declaration.
    pub span: Span,
    /// Compiled left-hand side (or boolean condition when `rhs` is `None`).
    pub lhs: Code,
    /// Optional compiled right-hand side for `assert lhs === rhs`.
    pub rhs: Option<Code>,
}

/// Compile every top-level pure `assert` in `checked.file` into a throwaway
/// `Plan`. Returns `Ok(None)` immediately with zero allocations when the file
/// declares no `assert` blocks (`P9`).
pub fn compile_assert_plan(
    checked: &Checked<'_>,
) -> Result<Option<(Plan, Vec<AssertItem>)>, Vec<LowerError>> {
    let asserts = checked.file.asserts();
    if asserts.is_empty() {
        return Ok(None);
    }

    let file = checked.file;
    let ex = &checked.expanded;
    let root = &ex.root;
    let is_fn = |name: &str| file.fns.iter().any(|f| f.name == name);
    let shared: Vec<contract_syntax::Expr> = file
        .fns
        .iter()
        .map(|f| contract_syntax::share_calls(&f.body, &is_fn))
        .collect();

    let mut l = Lowerer {
        authored_choices: None,
        b: PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, compiler_identity()),
        window_margin_themes: std::cell::OnceCell::new(),
        margin_values: &file.names.margin_values,
        field_defaults: file.names.vnext().map(|vn| &vn.field_defaults),
        theme: Vec::new(),
        inherited_dials: Vec::new(),
        sites: None,
        text_styles: None,
        origin: None,
        types: &checked.types,
        sharing: sharing::Sharing::new(ex),
        root,
        reveal_view: &root.view,
        canvas_targets: Default::default(),
        ty_ids: BTreeMap::new(),
        slots: Vec::new(),
        derives: Vec::new(),
        static_data_derives: BTreeMap::new(),
        in_early_root_slot_init: false,
        resources: Vec::new(),
        mutations: Vec::new(),
        mutation_slots: Vec::new(),
        slot_names: root_names::slots(root),
        action_names: root_names::first(root.actions.iter().map(|a| a.name.as_str())),
        mutation_names: root_names::first(root.mutations.iter().map(|m| m.name.as_str())),
        source_params: BTreeMap::new(),
        source_secrets: BTreeMap::new(),
        actions: Vec::new(),
        styles: BTreeMap::new(),
        omitted_styles: BTreeMap::new(),
        decorations: BTreeMap::new(),
        decoration_scopes: BTreeMap::new(),
        atoms: BTreeMap::new(),
        atom_scopes: BTreeMap::new(),
        keyframes: BTreeMap::new(),
        fns: file
            .fns
            .iter()
            .zip(&shared)
            .map(|(f, body)| (f.name.as_str(), (f, body)))
            .collect(),
        fn_budget: crate::expr::FnBudget::default(),
        svg_depth: 0,
        in_dl_group: false,
        element_children: false,
        row_depth: 0,
        list_actions: Default::default(),
        parent_positioned: true,
        site_parent: None,
        site_slot_hosts: Vec::new(),
        parent_bounded_column: false,
        parent_stacks: true,
        parent_horizontal_flex: Some(false),
        button_context: None,
        menu_parent: None,
        nav_place: Default::default(),
        declared_routes: routes::DeclaredRoutesMeta::from_file(file),
        route_entry_var: None,
        route_arm_name: None,
        hint_ids: Default::default(),
        host_transforms: Default::default(),
        inherited_styles: Vec::new(),
        arm_scopes: BTreeMap::new(),
        declaration_arms: Default::default(),
        carried_rows: &[],
        font_stacks: BTreeMap::new(),
        declared_fonts: BTreeMap::new(),
        font_files: Vec::new(),
        fixed: BTreeMap::new(),
        errors: Vec::new(),
        locale: None,
        sets_locale: false,
        format: None,
        narrow_weekdays: false,
        texts_used: Default::default(),
        profile: Profile::Web,
        control_parts: Vec::new(),
        library_buttons: Vec::new(),
        part_names: Vec::new(),
        library_nodes: Vec::new(),
        components: components::Compiled::default(),
        cx: crate::cx::LowerCx::default(),
    };

    if let Err(e) = l.declare_shapes(file) {
        return Err(vec![e]);
    }

    let scope = Scope::default();
    let mut items = Vec::with_capacity(asserts.len());
    let mut errors = Vec::new();
    for a in asserts {
        match l.expr_code(&a.lhs, &scope, 0) {
            Ok(lhs) => {
                let rhs = match &a.rhs {
                    Some(rhs_expr) => match l.expr_code(rhs_expr, &scope, 0) {
                        Ok(code) => Some(code),
                        Err(e) => {
                            errors.push(e);
                            continue;
                        }
                    },
                    None => None,
                };
                items.push(AssertItem {
                    span: a.span,
                    lhs,
                    rhs,
                });
            }
            Err(e) => errors.push(e),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    if l.locale.is_some() || matches!(l.format, Some(Some(_))) {
        l.bake_texts().map_err(|e| vec![e])?;
    }

    let plan = l.b.finish().map_err(|e| {
        vec![LowerError {
            id: "lower-invalid-plan",
            message: format!("{e:?}"),
            span: asserts[0].span,
        }]
    })?;
    Ok(Some((plan, items)))
}

/// One compiled pure route `pages=<expr>` item inside the throwaway evaluation `Plan` (`LLP 1235` D1).
#[derive(Debug, Clone)]
pub struct RoutePagesItem {
    /// Route name (`RouteDecl::name`).
    pub route_name: String,
    /// Route pattern (`RouteDecl::pattern`).
    pub pattern: String,
    /// Authored span of the `pages=` attribute.
    pub span: Span,
    /// Compiled `pages=` expression bytecode returning `string[]`.
    pub code: Code,
}

/// Compile every pure `pages=<expr>` route attribute in `checked.file` into a
/// throwaway `Plan` for canonical `exact-core-eval` evaluation (`LLP 1235` D1).
/// Returns `Ok(None)` immediately with zero allocations when no route uses pure `pages=`.
pub fn compile_route_pages_plan(
    checked: &Checked<'_>,
) -> Result<Option<(Plan, Vec<RoutePagesItem>)>, Vec<LowerError>> {
    let Some(routes_decl) = &checked.file.routes else {
        return Ok(None);
    };
    let pure_rows: Vec<(&contract_syntax::RouteDecl, &contract_syntax::Attr)> = routes_decl
        .rows
        .iter()
        .filter_map(|row| {
            let field = row.fields.iter().find(|f| f.name == "pages")?;
            if contract_types::routes::is_external_pages_call(&field.value, &checked.types.shapes) {
                None
            } else {
                Some((row, field))
            }
        })
        .collect();
    if pure_rows.is_empty() {
        return Ok(None);
    }

    let file = checked.file;
    let ex = &checked.expanded;
    let root = &ex.root;
    let is_fn = |name: &str| file.fns.iter().any(|f| f.name == name);
    let shared: Vec<contract_syntax::Expr> = file
        .fns
        .iter()
        .map(|f| contract_syntax::share_calls(&f.body, &is_fn))
        .collect();

    let mut l = Lowerer {
        authored_choices: None,
        b: PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, compiler_identity()),
        window_margin_themes: std::cell::OnceCell::new(),
        margin_values: &file.names.margin_values,
        field_defaults: file.names.vnext().map(|vn| &vn.field_defaults),
        theme: Vec::new(),
        inherited_dials: Vec::new(),
        sites: None,
        text_styles: None,
        origin: None,
        types: &checked.types,
        sharing: sharing::Sharing::new(ex),
        root,
        reveal_view: &root.view,
        canvas_targets: Default::default(),
        ty_ids: BTreeMap::new(),
        slots: Vec::new(),
        derives: Vec::new(),
        static_data_derives: BTreeMap::new(),
        in_early_root_slot_init: false,
        resources: Vec::new(),
        mutations: Vec::new(),
        mutation_slots: Vec::new(),
        slot_names: root_names::slots(root),
        action_names: root_names::first(root.actions.iter().map(|a| a.name.as_str())),
        mutation_names: root_names::first(root.mutations.iter().map(|m| m.name.as_str())),
        source_params: BTreeMap::new(),
        source_secrets: BTreeMap::new(),
        actions: Vec::new(),
        styles: BTreeMap::new(),
        omitted_styles: BTreeMap::new(),
        decorations: BTreeMap::new(),
        decoration_scopes: BTreeMap::new(),
        atoms: BTreeMap::new(),
        atom_scopes: BTreeMap::new(),
        keyframes: BTreeMap::new(),
        fns: file
            .fns
            .iter()
            .zip(&shared)
            .map(|(f, body)| (f.name.as_str(), (f, body)))
            .collect(),
        fn_budget: crate::expr::FnBudget::default(),
        svg_depth: 0,
        in_dl_group: false,
        element_children: false,
        row_depth: 0,
        list_actions: Default::default(),
        parent_positioned: true,
        site_parent: None,
        site_slot_hosts: Vec::new(),
        parent_bounded_column: false,
        parent_stacks: true,
        parent_horizontal_flex: Some(false),
        button_context: None,
        menu_parent: None,
        nav_place: Default::default(),
        declared_routes: routes::DeclaredRoutesMeta::from_file(file),
        route_entry_var: None,
        route_arm_name: None,
        hint_ids: Default::default(),
        host_transforms: Default::default(),
        inherited_styles: Vec::new(),
        arm_scopes: BTreeMap::new(),
        declaration_arms: Default::default(),
        carried_rows: &[],
        font_stacks: BTreeMap::new(),
        declared_fonts: BTreeMap::new(),
        font_files: Vec::new(),
        fixed: BTreeMap::new(),
        errors: Vec::new(),
        locale: None,
        sets_locale: false,
        format: None,
        narrow_weekdays: false,
        texts_used: Default::default(),
        profile: Profile::Web,
        control_parts: Vec::new(),
        library_buttons: Vec::new(),
        part_names: Vec::new(),
        library_nodes: Vec::new(),
        components: components::Compiled::default(),
        cx: crate::cx::LowerCx::default(),
    };

    if let Err(e) = l.declare_shapes(file) {
        return Err(vec![e]);
    }

    let scope = Scope::default();
    let mut items = Vec::with_capacity(pure_rows.len());
    let mut errors = Vec::new();
    for (row, field) in &pure_rows {
        match l.expr_code(&field.value, &scope, 0) {
            Ok(code) => items.push(RoutePagesItem {
                route_name: row.name.clone(),
                pattern: row.pattern.clone(),
                span: field.span,
                code,
            }),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    if l.locale.is_some() || matches!(l.format, Some(Some(_))) {
        l.bake_texts().map_err(|e| vec![e])?;
    }

    let plan = l.b.finish().map_err(|e| {
        vec![LowerError {
            id: "lower-invalid-plan",
            message: format!("{e:?}"),
            span: pure_rows[0].1.span,
        }]
    })?;
    Ok(Some((plan, items)))
}
