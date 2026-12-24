//! Top-level ES component factory emission for `component_defs`/`component_uses`
//! (`LLP 1243.002` D3).
//!
//! Each compiled-once `component_defs` entry lowers once to a sibling top-level factory
//! `function _c<def_id>(k,$p){...}` inside `ViewFunctions`, and each `component_uses` site
//! emits one compact call `..._c<def_id>(<use_key>,[arg0,arg1,...])` interleaved by `order`.
//!
//! - Uses JSON-array occurrence keys (`JSON.stringify([...JSON.parse(k||'[]'),['u',<use>]])`)
//!   when `scope.qualified_keys` is true, or `k+':u<use>'` otherwise, matching
//!   `web/src/resource.rs` and `web/src/route-instances.js`.
//! - A repeated fill replaces the component step with its slot site. Its row keys stay in
//!   order and the last component step still names the caller.
//! - Supports dynamic numeric/length/px/color/text/prop bindings fed by component value props
//!   (`$p[idx]`) and def-local derives.

use crate::events::Template;
use crate::{
    census::Census,
    expr::{self, Scope},
    plan::Plan,
    projection::styles::{css_name, disposition, Disposition, Printer},
    resource::quote,
    visit_writes::finite_writes,
};
use exact_core_engine::style_snapshot::SsrOccurrence;
use exact_kernel_style::StyleId;
use exact_plan::{BindingsRow, Code, ComponentUsesId, DerivesId, Opcode, TypeKind};

/// Format a numeric or tint binding that reads a component prop.
pub(crate) fn dynamic_style(
    plan: &Plan,
    b: &BindingsRow,
    scope: &Scope,
    leaf: &mut impl FnMut(&exact_plan::Value) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let Some((def, start, len, _)) = scope.component_def else {
        return Ok(None);
    };
    let Some(style_id) = StyleId::from_bit(u32::from(b.id)) else {
        return Ok(None);
    };
    let Disposition::Print(printer) = disposition(style_id) else {
        return Ok(None);
    };
    match printer {
        // A numeric prop can feed a string like `25%`. Let the checked length
        // printer keep the expression's unit, just as it does for an inline use.
        Printer::Length if crate::bindings::styles::numeric(b).is_some() => return Ok(None),
        Printer::Px | Printer::Length | Printer::Number | Printer::Percent => {}
        _ if style_id == StyleId::TextColor => {}
        _ => return Ok(None),
    }
    let ops = crate::plan::decode(plan, b.expr).map_err(|e| format!("{e:?}"))?;
    if style_id == StyleId::TextColor {
        let [load, ret] = ops.as_slice() else {
            return Ok(None);
        };
        if load.op != Opcode::LoadDerive || ret.op != Opcode::Return {
            return Ok(None);
        }
        let prop = load.args[0] as u32;
        if !(start..start + len).contains(&prop)
            || plan.type_(plan.derive(DerivesId(prop)).ty).kind != TypeKind::String
        {
            return Ok(None);
        }
        return svg_tint_style(plan, def, prop - start, leaf);
    }
    let reads_numeric_prop = ops.iter().any(|i| {
        i.op == Opcode::LoadDerive
            && plan
                .derives
                .get(i.args[0] as usize)
                .is_some_and(|d| plan.type_(d.ty).kind == TypeKind::Number)
    });
    if !reads_numeric_prop {
        return Ok(None);
    }
    let (value, literal_length_arms) = expr::lower_with_literal_length_arms(plan, b.expr, scope)?;
    if matches!(printer, Printer::Px | Printer::Length) && literal_length_arms {
        return expr::finite(plan, b.expr, scope, leaf).map(|(css, _)| Some(css));
    }
    let prop = css_name(style_id);
    let expr = match printer {
        Printer::Px | Printer::Length => {
            format!("'{prop}:'+(({value})===0?'0':({value})+'px')+';'")
        }
        Printer::Percent => format!("'{prop}:'+({value})+'%;'"),
        Printer::Number => format!("'{prop}:'+({value})+';'"),
        _ => unreachable!(),
    };
    Ok(Some(expr))
}

/// Format each possible tint once. The caller still passes the original string
/// because other bindings in the same body can also read the prop.
fn svg_tint_style(
    plan: &Plan,
    def: u32,
    index: u32,
    leaf: &mut impl FnMut(&exact_plan::Value) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let mut colors = std::collections::BTreeMap::new();
    for u in plan.component_uses.iter().filter(|u| u.def.0 == def) {
        let arg = u
            .args
            .iter()
            .nth(index as usize)
            .ok_or("missing tint argument")?;
        expr::finite(
            plan,
            plan.arg(arg).expr,
            &Scope::at_use(plan, u),
            &mut |v| {
                let key = quote(v.as_str().ok_or("expected a string tint")?);
                if let std::collections::btree_map::Entry::Vacant(entry) = colors.entry(key) {
                    entry.insert(leaf(v)?);
                }
                Ok(String::new())
            },
        )?;
    }
    Ok(match colors.len() {
        0 => None,
        1 => colors.into_values().next(),
        _ => {
            let entries =
                crate::resource::comma(colors.into_iter().map(|(k, css)| format!("{k}:{css}")));
            Some(format!("({{{entries}}}[$p[{index}]])"))
        }
    })
}

/// Each render of an instance registers its def's timers with the page clock
/// (`component_def_timers`, `clock-instances.js`): the clock reads each gate, key and
/// delay before the turn commits and arms the instance's row as it arms the root's.
fn def_timers(
    plan: &Plan,
    def: exact_plan::ComponentDefsId,
    scope: &Scope,
    census: &mut Census,
) -> Result<String, String> {
    let Some(row) = plan.component_def_timers.iter().find(|r| r.def == def) else {
        return Ok(String::new());
    };
    let &(owner, _) = plan
        .local_slots(plan.component_def(def).arm)
        .first()
        .ok_or("a def's timers need its local state")?;
    let mut out = format!("const $o=routeLocal({owner},k).identity;");
    for index in row.timers.start..row.timers.start + row.timers.len {
        let t = &plan.timers[index as usize];
        let site = format!("def_timer:{index}");
        let mut action_scope = scope.clone();
        action_scope.ordered = true;
        action_scope.timer_clock = crate::admission::clock::reads(plan, plan.action(t.action).body);
        let sample = crate::admission::clock::action_sample(action_scope.timer_clock, t.frame);
        let gate = if t.gated {
            census.expression(plan, t.gate, scope, &format!("{site}:gate"))
        } else {
            "true".into()
        };
        let key = if t.keyed {
            census.expression(plan, t.key, scope, &format!("{site}:key"))
        } else {
            "true".into()
        };
        let (interval, delay) = match plan.delay_for_timer(exact_plan::TimersId(index)) {
            _ if t.frame => ("Infinity".into(), "null".into()),
            Some(code) if t.interval_ms == 0 => (
                "0".into(),
                format!(
                    "()=>{}",
                    census.expression(plan, code, scope, &format!("{site}:delay"))
                ),
            ),
            _ => (t.interval_ms.to_string(), "null".into()),
        };
        let action = census.action_expression(plan, t.action, &action_scope, &site);
        out.push_str(&format!(
            "clockTask($o,k+':t{index}',{interval},{},{},()=>({gate})?[{key}]:null,{delay},()=>{{{sample}{action}}});",
            !t.once && !t.frame,
            t.frame
        ));
    }
    Ok(out)
}

/// Emit one curried action-prop callback for a `component_use_actions` row.
///
/// The callback runs inside the caller's existing `turn(...)` started by the child's event
/// handler (so nested turns are never opened) and receives any remaining parameters from
/// the child (`p<k>, ...`), then the event when a callback acts on it.
fn emit_action_prop_arg(
    plan: &Plan,
    act_id: exact_plan::ComponentUseActionsId,
    use_id: ComponentUsesId,
    index: usize,
    scope: &Scope,
    census: &mut Census,
) -> String {
    let ua = plan.component_use_action(act_id);
    let target = plan.action(ua.target);
    let site = format!("use_action:{}:{index}", use_id.0);
    let curried_count = ua.curried.len as usize;
    let total_params = target.params.len as usize;
    let remaining = total_params.saturating_sub(curried_count);
    let rem_params: Vec<String> = (0..remaining)
        .map(|i| format!("p{}", curried_count + i))
        .collect();
    // The handler that calls the prop refuses an event that cannot be acted on.
    let event = |action| crate::commands::callback_event(plan, action, None).unwrap_or_default();
    let acts = event(ua.target);
    // A key handler leaves the event to a prop that acts on it for some use. The callback of
    // another use stops the key, as the handler does by itself.
    let prop = plan
        .def_frame(plan.component_use(use_id).def)
        .map(|frame| exact_plan::ActionsId(frame.action_props.start + index as u32));
    let stops = acts.is_none() && prop.and_then(event).is_some();
    let event = acts.clone().or_else(|| stops.then(|| "e".to_owned()));
    let mut curried_vals = Vec::with_capacity(curried_count);
    // The caller evaluates every argument before it checks one.
    let mut checks = String::new();
    for (ci, arg_id) in ua.curried.iter().enumerate() {
        let expr: Code = plan.arg(arg_id).expr;
        let arg_site = format!("{site}:c{ci}");
        let mut expr_scope = scope.clone();
        expr_scope.ordered = true;
        let mut val = census.expression(plan, expr, &expr_scope, &arg_site);
        if let Some(param) = target.params.iter().nth(ci) {
            let place = finite_writes::Site::Argument(expr);
            if let Some(check) = finite_writes::argument_check(plan, ua.target, param, place) {
                let name = quote(plan.str(plan.param(param).name));
                if curried_count == 1 {
                    val = format!("{check}({val},{name})");
                } else {
                    checks.push_str(&format!("{check}(p{ci},{name});"));
                }
            }
        }
        curried_vals.push(val);
    }
    let call_body =
        if let Some((_caller_def, caller_action_idx)) = plan.component_action_prop(ua.target) {
            let mut passed = Vec::with_capacity(curried_count + remaining);
            for ci in 0..curried_count {
                passed.push(format!("p{ci}"));
            }
            passed.extend(rem_params.iter().cloned().chain(acts));
            format!("$f[{caller_action_idx}]({});", passed.join(","))
        } else {
            let mut action_scope = scope.clone();
            action_scope.ordered = true;
            action_scope.callback_event = acts.is_some();
            census.action_expression(plan, ua.target, &action_scope, &site)
        };
    for (index, param) in target.params.iter().enumerate().skip(curried_count) {
        let place = finite_writes::Site::Passed(act_id.0, index);
        if let Some(check) = finite_writes::argument_check(plan, ua.target, param, place) {
            let name = quote(plan.str(plan.param(param).name));
            checks.push_str(&format!("{check}(p{index},{name});"));
        }
    }
    let mut inner = checks + &call_body;
    if stops {
        inner.insert_str(0, "e?.stopPropagation();");
    }
    for (ci, val) in curried_vals.into_iter().enumerate().rev() {
        inner = format!("((p{ci})=>{{{inner}}})({val});");
    }
    let params: Vec<_> = rem_params.into_iter().chain(event).collect();
    let callback = format!("({})=>{{{inner}}}", params.join(","));
    if let Some(test) = plan.event_field_read(ua.target, crate::events::WITHIN) {
        format!("Object.assign({callback},{{within:{test}}})")
    } else {
        callback
    }
}

/// The fill reads state in its caller. Replace the innermost use with the outlet so that
/// state lookup finds the caller and repeated outlets still have distinct keys.
pub(crate) fn fill_key(plan: &Plan, census: &mut Census, scope: &Scope, slot: usize) -> String {
    if !plan.keyed_fills().contains(&plan.component_slots[slot].def) {
        return String::new();
    }
    if !scope.qualified_keys {
        return format!("k+':s{slot}'");
    }
    let fill = census.view_functions.declare(
        "k,i",
        "const p=JSON.parse(k);p[p.findLastIndex(s=>s[0]==='u')]=['s',i];return JSON.stringify(p)",
    );
    format!("{fill}(k,{slot})")
}

/// Match the factory and `fill_key` when the document publishes qualified keys.
pub(crate) fn qualified_step(plan: &Plan, step: SsrOccurrence<'_>) -> Option<String> {
    match step {
        SsrOccurrence::Component(id) => Some(format!(r#"["u",{}]"#, id.0)),
        SsrOccurrence::Row(region, key, ordinal) => {
            let key = crate::resource::row_key(key);
            Some(serde_json::to_string(&(region.0, format!("{key}:{ordinal}"))).unwrap())
        }
        SsrOccurrence::Fill(slot, shown) => plan
            .keyed_fills()
            .contains(&plan.component_slot(slot).def)
            .then(|| {
                let outlet = format!(r#"["s",{}]"#, slot.0);
                let tail = shown
                    .into_iter()
                    .skip(1)
                    .filter_map(|s| qualified_step(plan, s));
                crate::resource::comma(std::iter::once(outlet).chain(tail))
            }),
    }
}

/// Emit one `component_uses` call site (`<= 96 B` for typical pure-display uses) with
/// JSON-structured occurrence keys when `scope.qualified_keys` is active.
pub(crate) fn emit_use_call(
    plan: &Plan,
    use_id: ComponentUsesId,
    scope: &Scope,
    census: &mut Census,
    split: bool,
    mut emit_body: impl FnMut(
        &Plan,
        exact_plan::ArmsId,
        &mut Census,
        &Scope,
        bool,
    ) -> Result<String, String>,
) -> Result<String, String> {
    let u = plan.component_use(use_id);
    let def = plan.component_def(u.def);
    let df = plan.def_frame(u.def);
    let uf = plan.use_frame(use_id);
    let idx = u.def.0;
    let factory = format!("_c{idx}");
    let has_props = !def.props.is_empty();
    let has_actions = df.is_some_and(|f| !f.action_props.is_empty());
    let has_slot = plan.component_slots.iter().any(|sl| sl.def == u.def);
    // The declaration and every call use the same three optional arguments.
    if census.emitted_component_defs.insert(idx) {
        let carrier_region = plan.arm(def.arm).region.0;
        let mut def_scope = Scope::default();
        def_scope.turns = scope.turns;
        def_scope.flat = scope.flat;
        def_scope.instances = scope.instances || df.is_some_and(|f| f.slots.len > 0);
        def_scope.qualified_keys = scope.qualified_keys;
        def_scope.guarded_resource = scope.guarded_resource;
        def_scope.component_def = Some((idx, def.props.start, def.props.len, carrier_region));
        def_scope.component_def_has_actions = has_actions;
        def_scope.component_def_has_slot = has_slot;
        // Push the carrier region frame so `owner_frames` / `scope.owner()` finds `def.arm`.
        def_scope = def_scope.with(None, None, false).in_region(carrier_region);

        // Emit def-local derives (if any) as local `const _d<k>=...;` bindings or lazy thunks
        // when read inside the body; expressions evaluate them via `expr::lower` in `def_scope`.
        let body = emit_body(plan, def.arm, census, &def_scope, split)?;
        let timers = def_timers(plan, u.def, &def_scope, census)?;
        // The body initializes local state, including initializers that read props.
        let body = if timers.is_empty() {
            format!("return {body}")
        } else {
            format!("const $view={body};{timers}return $view")
        };
        let mut params = String::from("k");
        params.push_if(has_props, ",$p");
        params.push_if(has_actions, ",$f");
        params.push_if(has_slot, ",$s");
        census
            .view_functions
            .declare_named(&factory, &params, &body);
    }
    let key_expr = if scope.qualified_keys {
        format!(
            "JSON.stringify([...JSON.parse(k||'[]'),['u',{}]])",
            use_id.0
        )
    } else {
        format!("k+':u{}'", use_id.0)
    };
    let mut call_args = vec![key_expr];
    if has_props {
        let args = crate::resource::comma(u.args.iter().enumerate().map(|(i, arg)| {
            let site = format!("use:{}:{i}", use_id.0);
            census.expression(plan, plan.arg(arg).expr, scope, &site)
        }));
        call_args.push(format!("[{args}]"));
    }
    if has_actions {
        let ids = uf.into_iter().flat_map(|f| f.action_args.iter());
        let actions = crate::resource::comma(
            ids.enumerate()
                .map(|(i, id)| emit_action_prop_arg(plan, id, use_id, i, scope, census)),
        );
        call_args.push(format!("[{actions}]"));
    }
    if has_slot {
        let slot_expr = match uf.and_then(|f| f.slot_arm) {
            Some(slot_arm) => {
                // Evaluate slot fill in the caller's lexical scope (preserving caller `$p`/`$a`/`$s`
                // and item bindings) and hoist to a top-level view function when `scope.flat` is
                // active so nested closures never accumulate across deep slot-wrapper chains.
                let slot_body = emit_body(plan, slot_arm, census, scope, split)?;
                let param =
                    crate::control_emission::choose(plan.keyed_fills().contains(&u.def), "k", "()");
                if scope.flat {
                    let env = crate::shapes::environment(plan, scope);
                    let params = crate::resource::comma(
                        std::iter::once("k").chain(env.iter().map(String::as_str)),
                    );
                    let helper = census
                        .view_functions
                        .declare(&params, &format!("return {slot_body}"));
                    format!("{param}=>{helper}({params})")
                } else {
                    format!("{param}=>{slot_body}")
                }
            }
            None => "null".into(),
        };
        call_args.push(slot_expr);
    }
    let call = format!("{factory}({})", call_args.join(","));
    if let Some(depth) = crate::routes::split::visit_depth(plan, u).filter(|_| split) {
        let visit = scope.row_item(plan, depth).ok_or("missing split visit")?;
        let pane = census.view_functions.declare(
            "id,rows",
            "const top=id===routeTop()[0];return rows.map(row=>({...row,inert:!top,attrs:{...row.attrs,'data-route-top':top,'data-exact-visit':id}}))",
        );
        return Ok(format!("...{pane}({visit}[0],{call})"));
    }
    Ok(format!("...{call}"))
}

#[cfg(test)]
#[path = "../tests/support/component_dom.rs"]
pub(crate) mod component_dom;
#[cfg(test)]
#[path = "component_factories_tests.rs"]
mod length_tests;

#[cfg(test)]
pub(crate) mod tests {
    use crate::chunk_api::{check_chunk_ratchets, FunctionSpan};
    use crate::tests::{app_index, build_app};
    use std::path::Path;

    pub(super) use super::component_dom::extract_scripts;

    pub(crate) fn collect_function_spans(js: &str) -> Vec<FunctionSpan> {
        use oxc_ast::AstKind;
        use oxc_span::GetSpan;
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&allocator, js, oxc_span::SourceType::mjs()).parse();
        assert!(
            parsed.diagnostics.is_empty(),
            "emitted web JS must parse cleanly: {:?}",
            parsed.diagnostics
        );
        let built = oxc_semantic::SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program);
        let nodes = built.semantic.nodes();
        let mut spans = Vec::new();
        for node in nodes.iter() {
            let bytes = match node.kind() {
                AstKind::Function(f) => f
                    .body
                    .as_ref()
                    .map(|b| (b.span.end - b.span.start) as usize),
                AstKind::ArrowFunctionExpression(a) => {
                    let s = a.body.span();
                    Some((s.end - s.start) as usize)
                }
                _ => None,
            };
            let Some(bytes) = bytes else { continue };
            let enclosing_fns = nodes
                .ancestors(node.id())
                .skip(1)
                .filter(|anc| {
                    matches!(
                        anc.kind(),
                        AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)
                    )
                })
                .count();
            // Depth 0 is module top-level or outer IIFE/export wrapper; depth >= 2 is a
            // nested closure inside a helper/view function.
            spans.push(FunctionSpan {
                nested: enclosing_fns >= 2,
                bytes,
            });
        }
        spans
    }

    #[track_caller]
    pub(super) fn component_page(manifest: &str, source: &str) -> String {
        let (dir, result) = build_app(manifest, source, false);
        assert_eq!(result.exit_code, 0, "{result:?}");
        std::fs::read_to_string(dir.path().join("out/index.html")).unwrap()
    }

    fn repeated_component_app(uses: usize) -> String {
        let variants = [
            "neutral", "info", "success", "warning", "danger", "accent", "muted",
        ];
        let mut s = String::from(
            "component App\n  state flipped = false\n  action toggle\n    flipped = !flipped\n  view\n    column\n      button \"Toggle\" press=toggle\n",
        );
        for i in 0..uses {
            let v = variants[i % variants.len()];
            s.push_str(&format!(
                "      Badge(variant=\"{v}\", label=\"Item {i}\", active=flipped)\n"
            ));
        }
        s.push_str(
            r##"
component Badge
  props
    variant: string
    label: string
    active: bool
  derive bg = variant == "danger" ? "#dc2626" : variant == "warning" ? "#d97706" : variant == "success" ? "#16a34a" : variant == "info" ? "#2563eb" : variant == "accent" ? "#7c3aed" : variant == "muted" ? "#6b7280" : "#374151"
  derive fg = variant == "warning" ? "#111827" : "#ffffff"
  derive caption = active ? `${label} (on)` : label
  view
    row gap=6 padding="4px 8px" border-radius=6 background-color=bg
      text caption color=fg font-size=12 font-weight=600
      if active
        text "live" color=fg font-size=10
"##,
        );
        s
    }

    /// W10 scaling law + structural hoisting ratchets (`LLP 1243.002` D3):
    /// 50 vs. 400 uses of a compiled-once component emits one top-level `_c0(k,$p)` factory,
    /// `<= 96 B/use` JS growth, `0` nested closures >= 4,096 B, and body-span ratio <= 2.25x.
    #[test]
    fn web_component_factories_obey_w10_linear_js_and_hoisting_ratchets() {
        let app_json = r#"{"name":"badge-w10","id":"com.example.badgew10","app":{"id":"com.example.badgew10","name":"badge-w10"}}"#;
        let scripts =
            |uses| extract_scripts(&component_page(app_json, &repeated_component_app(uses)));
        let js50 = scripts(50);
        let js400 = scripts(400);
        assert!(
            js50.contains("function _c0(") && js400.contains("function _c0("),
            "expected top-level _c0 component factory in emitted JS"
        );
        assert_eq!(
            js400.matches("function _c0(").count(),
            1,
            "component factory must be emitted exactly once"
        );
        let delta = js400.len().saturating_sub(js50.len());
        let per_use = delta as f64 / 350.0;
        eprintln!(
            "web component factories W10: 50 uses JS={} B, 400 uses JS={} B, delta={} B ({per_use:.2} B/use)",
            js50.len(),
            js400.len(),
            delta
        );
        assert!(
            delta <= 350 * 96,
            "web JS growth per component use exceeded 96 B/use: {per_use:.2} B/use"
        );

        let spans400 = collect_function_spans(&js400);
        let ratio = check_chunk_ratchets(js400.len(), &spans400)
            .expect("web component factory chunk must satisfy hoisting & body-span ratchets");
        eprintln!("web component factories W10 body-span ratio: {ratio}% (limit 225%)");
    }

    /// Verify `apps/hello` stays bit-identical (`286 B` `index.html`, `0 B` JS) alongside
    /// compiled-once component emission (`apps/shop` factories are checked in `data_split_tests`).
    #[test]
    fn hello_stays_zero_js_with_component_factories_enabled() {
        let hello_html = app_index("hello");
        assert!(!hello_html.contains("<script"), "hello must emit 0 B JS");
        assert_eq!(hello_html.len(), 286, "hello index.html must remain 286 B");
    }

    fn curve_d_slot_wrapper_app(depth: usize) -> String {
        let mut s = String::from(
            "component App\n  state label = \"leaf\"\n  action flip\n    label = label == \"leaf\" ? \"flipped\" : \"leaf\"\n  view\n    column\n      button \"Flip\" press=flip\n      L0()\n        text label\n      L0()\n        text label\n",
        );
        for d in 0..depth {
            if d + 1 < depth {
                s.push_str(&format!(
                    "\ncomponent L{d}\n  slot\n  view\n    column\n      L{next}()\n        children\n      L{next}()\n        children\n",
                    next = d + 1
                ));
            } else {
                s.push_str(&format!(
                    "\ncomponent L{d}\n  slot\n  view\n    row\n      children\n      children\n"
                ));
            }
        }
        s
    }

    /// The trace `script` prints for instance `a` of `def` in a page that shares it with a
    /// second use, then in one with a single use, which inlines it.
    fn shared_and_inline_traces(def: &str, script: &str) -> [String; 2] {
        let app_json = r#"{"name":"timers","id":"com.example.timers","app":{"id":"com.example.timers","name":"timers"}}"#;
        let page = |uses: &str| {
            let js = extract_scripts(&component_page(
                app_json,
                &format!("component App\n  view\n    column\n{uses}\n{def}"),
            ));
            let trace = super::component_dom::run(&js, script);
            let trace = trace
                .trim_end()
                .trim_end_matches("DOM_OK")
                .trim()
                .to_owned();
            (js.contains("function _c0("), trace)
        };
        let (shared, two) = page("      Use(label=\"a\")\n      Use(label=\"b\")");
        let (inlined, one) = page("      Use(label=\"a\")");
        assert!(
            shared && !inlined,
            "two uses share the def and one inlines it"
        );
        [two, one]
    }

    /// A new key starts the delay from the current turn. An invalid delay preserves
    /// both the previous key and the deadline.
    #[test]
    fn a_shared_instance_rekey_reads_its_delay_inside_the_turn_as_inline_does() {
        let def = r#"component Use
  props
    label: string
  state key = 0
  state ms = 100
  state rings = 0
  action ring
    rings = rings + 1
  action later
    key = 1
    ms = 250
  action never
    key = 2
    ms = 0
  task t key=key
    after(ms, ring)
  view
    column
      button appearance="none" press=later
        text "later"
      button appearance="none" press=never
        text "never"
      text `${label} ${key} ${rings}`
"#;
        let script = r#"
const a = () => walk(root).find(t => t.startsWith('a '));
const out = [];
advance(30); buttons(root)[0].onclick(ev());
advance(60); buttons(root)[1].onclick(ev()); out.push(a());
advance(279); out.push(a());
advance(280); out.push(a());
console.log(JSON.stringify(out));
"#;
        let [shared, inline] = shared_and_inline_traces(def, script);
        assert_eq!(shared, inline, "shared and inline differ");
        assert_eq!(inline, r#"["a 1 0","a 1 0","a 1 1"]"#);
    }

    #[test]
    fn instance_tasks_keep_the_initial_value_and_the_last_accepted_props() {
        let manifest = r#"{"name":"timers","id":"com.example.timers","app":{"id":"com.example.timers","name":"timers"}}"#;
        let src = r#"component App:
  state delta = 1
  state delay = 300
  action bad:
    delta = 9
    delay = 0
  view:
    column:
      button "bad" press=bad
      Bell(start=4, step=delta, ms=delay)
      Bell(start=8, step=2, ms=500)
component Bell(start: number, step: number, ms: number):
  state count = start
  action ring:
    count = count + step
  task bell key=step:
    after(ms, ring)
  view:
    text `count ${count}`
"#;
        let js = extract_scripts(&component_page(manifest, src));
        assert!(js.contains("function _c0("));
        super::component_dom::run(
            &js,
            r#"
const counts = () => walk(root).filter(t => t.startsWith('count ')).join(',');
const trace = [counts()];
advance(60); buttons(root)[0].onclick(ev());
advance(300); trace.push(counts());
advance(500); trace.push(counts());
if (trace.join('/') !== 'count 4,count 8/count 5,count 8/count 5,count 10') throw Error(trace.join('/'));
"#,
        );
    }

    /// A shared `every(frame)` runs once per presented frame, not on the clock, and
    /// retiring the page stops every instance's tasks.
    #[test]
    fn shared_frame_tasks_follow_the_page_frames_and_retirement_as_inline_does() {
        let def = r#"component Use
  props
    label: string
  state frames = 0
  state beats = 0
  state frameTime = 0
  state beatTime = 0
  action spin
    frames = frames + 1
    frameTime = performanceNow()
  action beat
    beats = beats + 1
    beatTime = performanceNow()
  task f mount
    every(frame, spin)
  task b mount
    every(100, beat)
  view
    text `${label} ${frames} ${beats} ${frameTime} ${beatTime}`
"#;
        let script = r#"
const a = () => walk(root).find(t => t.startsWith('a '));
const out = [];
frame(10); advance(100); out.push(a());
advance(150); detach(); advance(500); frame(510); out.push(a());
console.log(JSON.stringify(out));
"#;
        let [shared, inline] = shared_and_inline_traces(def, script);
        assert_eq!(shared, inline, "shared and inline differ");
        assert_eq!(inline, r#"["a 1 1 10 100","a 1 1 10 100"]"#);
    }

    /// A shared def's `every` and `after` tasks fire per instance on the web as CoreEngine fires them
    /// (`shared_def_timers_keep_each_instance_on_its_own_clock`): each instance's timer
    /// arms when its own state turns its gate on, on its own beat.
    #[test]
    fn shared_def_timers_fire_per_instance_on_the_web() {
        let app_json = r#"{"name":"beats","id":"com.example.beats","app":{"id":"com.example.beats","name":"beats"}}"#;
        let src = r##"component App
  view
    column
      Blink(label="a")
      Blink(label="b")

component Blink
  props
    label: string
  state n = 0
  state running = false
  state done = false
  action start
    running = true
  action tick
    n = n + 1
  action land
    done = true
  task beat when running
    every(100, tick)
  task once when running
    after(250, land)
  view
    button appearance="none" press=start
      text `${label} ${n} ${done}`
"##;
        let js = extract_scripts(&component_page(app_json, src));
        assert!(js.contains("function _c0("), "expected Blink compiled once");
        super::component_dom::run(
            &js,
            r#"
advance(30); buttons(root)[0].onclick(ev());
advance(160); buttons(root)[1].onclick(ev());
advance(450);
const t = walk(root);
if (JSON.stringify(t) !== JSON.stringify(['a 4 true', 'b 2 true'])) throw new Error('at 450 ms: ' + JSON.stringify(t));
advance(300);
const early = walk(root);
if (JSON.stringify(early) !== JSON.stringify(['a 4 true', 'b 2 true'])) throw new Error('clock went back: ' + JSON.stringify(early));
"#,
        );
    }

    #[test]
    fn a_framed_local_action_runs_its_action_prop_in_the_same_turn() {
        let app_json = r#"{"name":"calls","id":"com.example.calls","app":{"id":"com.example.calls","name":"calls"}}"#;
        let src = r##"component App
  state total = 0
  action add(k: number)
    total = total + k
  view
    column
      text `total:${total}`
      Stepper(label="a", step=add)
      Stepper(label="b", step=add)

component Stepper
  props
    label: string
    step: action(number)
  state taps = 0
  state seen = ""
  action tap
    let next = taps + 1
    taps = next
    step(next)
    seen = `${label}${next}`
  view
    button appearance="none" press=tap
      text `${label} ${taps} ${seen}`
"##;
        let js = extract_scripts(&component_page(app_json, src));
        assert!(
            js.contains("function _c0("),
            "expected Stepper compiled once"
        );
        super::component_dom::run(
            &js,
            r#"
buttons(root)[1].onclick(ev());
buttons(root)[1].onclick(ev());
const t = walk(root);
if (JSON.stringify(t) !== JSON.stringify(['total:3', 'a 0 ', 'b 2 b2'])) {
  throw new Error('after two taps on b: ' + JSON.stringify(t));
}
"#,
        );
    }

    // A shared body's own role and a `focus` on its own element must reach each use's DOM.
    #[test]
    fn a_shared_body_keeps_its_role_and_focuses_its_own_element() {
        let app_json = r#"{"name":"field","id":"com.example.field","app":{"id":"com.example.field","name":"field"}}"#;
        let src = r##"component App
  view
    column
      Field(id="a")
      Field(id="b")

component Field
  props
    id: string
  action go
    focus(id)
  view
    row role="region" aria-label=id
      input id=id aria-label=id
      button appearance="none" press=go
        text id
"##;
        let html = component_page(app_json, src);
        assert_eq!(html.matches(r#"role="region""#).count(), 2);
        let js = extract_scripts(&html);
        assert_eq!(js.matches("function _c0(").count(), 1);
        assert!(js.contains("focusById,$p[0]"), "{js}");

        let timed = src
            .replace(
                "  action go",
                "  state ready = true\n  task once when ready\n    after(50, go)\n  action go",
            )
            .replace(
                "      button appearance=\"none\" press=go\n        text id",
                "",
            );
        let js = extract_scripts(&component_page(app_json, &timed));
        assert!(js.contains("clockTask(") && js.contains("function focusById("));

        let literal = src.replace("focus(id)", r#"focus("a")"#);
        let js = extract_scripts(&component_page(app_json, &literal));
        assert_eq!(js.matches("function _c0(").count(), 1);
        let repeated = literal.replace(r#"id="b""#, r#"id="a""#);
        for source in [&repeated, &literal.replace("id=id", r#"id="a""#)] {
            let (_, result) = build_app(app_json, source, false);
            assert_ne!(result.exit_code, 0);
            assert!(
                result
                    .findings
                    .iter()
                    .any(|d| d.message.contains(r#"focus target "a" is ambiguous"#)),
                "{result:?}"
            );
        }
    }

    #[test]
    fn a_no_op_caller_action_passed_as_an_action_prop_does_nothing() {
        let app_json = r#"{"name":"noop","id":"com.example.noop","app":{"id":"com.example.noop","name":"noop"}}"#;
        let src = r##"component App
  action ignore(i: number)
    let n = i
  view
    column
      Stepper(label="a", step=ignore)
      Stepper(label="b", step=ignore)

component Stepper
  props
    label: string
    step: action(number)
  state taps = 0
  action tap
    let next = taps + 1
    taps = next
    step(next)
  view
    button appearance="none" press=tap
      text `${label} ${taps}`
"##;
        let js = extract_scripts(&component_page(app_json, src));
        assert_eq!(js.matches("function _c0(").count(), 1);
        super::component_dom::run(
            &js,
            r#"
buttons(root)[1].onclick(ev());
const t = walk(root);
if (JSON.stringify(t) !== JSON.stringify(['a 0', 'b 1'])) {
  throw new Error('after a tap on b: ' + JSON.stringify(t));
}
"#,
        );
    }

    #[test]
    fn a_refused_action_prop_points_at_the_callers_action() {
        let app_json = r#"{"name":"spans","id":"com.example.spans","app":{"id":"com.example.spans","name":"spans"}}"#;
        let src = r#"component App
  state total = 0
  action add(k: number)
    total = total + sin(k)
  action subtract(k: number)
    total = total - sin(k)
  action reset(base: number, k: number)
    total = base + k
  view
    column
      text `total:${total}`
      Stepper(up=add, down=reset(sin(total)))
      Stepper(up=reset(0), down=subtract)

component Stepper
  props
    up: action(number)
    down: action(number)
  view
    row
      button "Up" press=up(1)
      button "Down" press=down(1)
"#;
        let (_dir, env) = build_app(app_json, src, false);
        let expected = [
            ("use_action:0:0", 3, 3),
            ("use_action:0:1:c0", 12, 7),
            ("use_action:1:1", 5, 3),
        ];
        assert_eq!(env.findings.len(), expected.len(), "{:?}", env.findings);
        for (d, (site, line, column)) in env.findings.iter().zip(expected) {
            assert_eq!(d.actual.as_deref(), Some(site), "{d:?}");
            assert!(d.message.contains("Sin"), "{d:?}");
            let range = d
                .range
                .as_ref()
                .unwrap_or_else(|| panic!("no range: {d:?}"));
            assert!(range.file.ends_with("app.contract"), "{d:?}");
            assert_eq!((range.line, range.column), (line, column), "{d:?}");
        }
    }

    /// Slice B framed components on web (`LLP 1243.002` D3):
    /// 1. Stateful sibling components with local state, local actions, typed curried
    ///    `action(string)` props, and nested DAG child defs compile once into top-level
    ///    ES factories (`_cN(k,$p,$f)`), parse cleanly, and pass chunk hoisting ratchets.
    /// 2. Curve D depth-12 binary-branch `slot` wrappers (2^12 = 4,096 virtual leaf sites)
    ///    emit 12 linear top-level factories (`_c0`..`_c11`) with JS < 25 KB and 0 nested
    ///    closures >= 4,096 B (vs. exponential blowup under inlining).
    /// 3. `apps/shop` admits `ProductCard`, `MiniCard`, `ErrorState`, `Price`, `Icon`, and
    ///    `Skeleton` as compiled-once factories with compact cold `/` bytes.
    #[test]
    fn slice_b_framed_components_and_curve_d_emit_linear_web_factories() {
        let app_json = r#"{"name":"slice-b","id":"com.example.sliceb","app":{"id":"com.example.sliceb","name":"slice-b"}}"#;

        // 1. Stateful component + curried action(string) prop + nested child component
        let framed_src = r##"component App
  state picked = "none"
  action pick(tag: string, id: string)
    picked = `${tag}:${id}`
  view
    column
      text `picked:${picked}`
      ItemCard(id="a", title="Alpha", onPick=pick("first"))
      ItemCard(id="b", title="Beta", onPick=pick("second"))

component Tag
  props
    label: string
  view
    text label

component ItemCard
  props
    id: string
    title: string
    onPick: action(string)
  state expanded = false
  action toggle
    expanded = !expanded
  view
    column
      Tag(label=title)
      button "Toggle" press=toggle
      if expanded
        text `open:${id}`
      button "Pick" press=onPick(id)
"##;
        let html = component_page(app_json, framed_src);
        let js = extract_scripts(&html);
        assert!(
            js.contains("function _c0(") && js.contains("function _c1("),
            "expected both Tag and ItemCard factories (_c0, _c1) in emitted JS"
        );
        assert!(
            js.contains("routeLocal(") && js.contains("routeWrite("),
            "expected per-instance local state runtime for framed ItemCard"
        );
        assert!(
            js.contains("$f[0]("),
            "expected framed action-prop dispatch ($f[0]) in ItemCard factory"
        );
        let spans = collect_function_spans(&js);
        check_chunk_ratchets(js.len(), &spans)
            .expect("Slice B framed component chunk must pass hoisting ratchets");

        super::component_dom::run(
            &js,
            r#"
const t0 = walk(root);
if (JSON.stringify(t0) !== JSON.stringify(['picked:none', 'Alpha', 'Toggle', 'Pick', 'Beta', 'Toggle', 'Pick'])) {
  throw new Error('boot mismatch: ' + JSON.stringify(t0));
}
// Click first ItemCard Toggle (only card "a" opens; sibling "b" stays closed!)
buttons(root)[0].onclick(ev());
const t1 = walk(root);
if (JSON.stringify(t1) !== JSON.stringify(['picked:none', 'Alpha', 'Toggle', 'open:a', 'Pick', 'Beta', 'Toggle', 'Pick'])) {
  throw new Error('after toggle a mismatch: ' + JSON.stringify(t1));
}
// Click second ItemCard Pick (curried action prop pick("second")("b") -> "second:b")
buttons(root)[3].onclick(ev());
const t2 = walk(root);
if (JSON.stringify(t2) !== JSON.stringify(['picked:second:b', 'Alpha', 'Toggle', 'open:a', 'Pick', 'Beta', 'Toggle', 'Pick'])) {
  throw new Error('after pick b mismatch: ' + JSON.stringify(t2));
}
"#,
        );

        // 2. Curve D: depth-12 binary-branch slot wrappers (2^12 = 4,096 virtual leaf sites)
        let html_d = component_page(app_json, &curve_d_slot_wrapper_app(12));
        let js_d = extract_scripts(&html_d);
        let d_factories = (0..12)
            .filter(|i| js_d.contains(&format!("function _c{i}(")))
            .count();
        eprintln!(
            "Curve D depth-12 web: factories={d_factories}/12, js={} B, html={} B",
            js_d.len(),
            html_d.len()
        );
        assert_eq!(
            d_factories, 12,
            "expected all 12 Curve D slot-wrapper levels compiled once as _c0.._c11"
        );
        assert!(
            js_d.len() < 25 * 1024,
            "Curve D depth-12 web JS must stay < 25 KB (linear in depth, not 2^12), got {} B",
            js_d.len()
        );
        let spans_d = collect_function_spans(&js_d);
        check_chunk_ratchets(js_d.len(), &spans_d)
            .expect("Curve D depth-12 chunk must satisfy hoisting ratchets");

        // 3. Real app (`apps/shop`): verify Slice B admits ErrorState (5 framed action-prop uses),
        //    ProductCard (2 framed action-prop uses + nested Price$a11y), alongside BackIcon,
        //    Price$a11y, Skeleton, and Spinner (6 defs, 29 uses; conditional `<svg>` `Icon` stays
        //    inline for build-time vector baking).
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (shop_plan, _) = contract::compile_path_mapped_with_omissions(
            &root.join("apps/shop/app.contract"),
            false,
        )
        .unwrap();
        let def_names: Vec<&str> = shop_plan
            .component_defs
            .iter()
            .map(|d| shop_plan.str(d.name))
            .collect();
        eprintln!(
            "apps/shop Slice B plan: component_defs={def_names:?}, component_uses={}, def_frames={}, use_frames={}, use_actions={}",
            shop_plan.component_uses.len(),
            shop_plan.component_def_frames.len(),
            shop_plan.component_use_frames.len(),
            shop_plan.component_use_actions.len(),
        );
        for expected in [
            "BackIcon",
            "ErrorState",
            "Price$a11y",
            "ProductCard",
            "Skeleton",
            "Spinner",
        ] {
            assert!(
                def_names.contains(&expected),
                "expected apps/shop to compile `{expected}` under Slice B, got {def_names:?}"
            );
        }
        assert!(
            shop_plan.component_def_frames.len() >= 2 && shop_plan.component_use_actions.len() >= 7,
            "expected apps/shop ErrorState + ProductCard framed action props to compile into component_def_frames/component_use_actions, got defs={} actions={}",
            shop_plan.component_def_frames.len(),
            shop_plan.component_use_actions.len(),
        );
    }
}
