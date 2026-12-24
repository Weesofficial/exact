//! The asynchronous slice is held to Engine::deliver until LLP 1172.011 step 3a.
use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
pub(crate) use crate::expr::expr;
use crate::expr::{lower, Scope};
use crate::grouped;
use crate::mode;
use crate::projection::props;
use crate::tx_opt::is_unconditional_static_keep as keep_static;
use crate::{active, census::Census, plan::Plan, projection::Page, routes::plain_link};
use exact_core_engine::style_snapshot::SsrOccurrence;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, BindingKind, Code, NodesId, Value};
type Checked<T> = Result<T, String>;
#[path = "range-rows.rs"]
pub(crate) mod range_rows;
#[path = "view-arms.rs"]
mod view_arms;
pub(crate) use view_arms::repeat_keys_qualified;
/// Write a JavaScript argument or field list without staging the rendered items.
pub(crate) fn comma(items: impl IntoIterator<Item = impl std::fmt::Display>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (index, item) in items.into_iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write!(out, "{item}").unwrap();
    }
    out
}

pub(crate) fn quote(s: &str) -> String {
    crate::sanitize::escape_inline_script(&serde_json::to_string(s).unwrap())
}

pub(crate) fn js_value(v: &Value) -> Option<String> {
    script_value::<false>(v).ok()
}

// Placeholders keep JSON number and string spellings. Folded derives use
// JavaScript number spelling and preserve negative zero.
fn script_value<const PLACEHOLDER: bool>(v: &Value) -> Checked<String> {
    let mut out = String::new();
    push_js_value::<PLACEHOLDER>(v, &mut out)?;
    Ok(out)
}

fn push_js_value<const PLACEHOLDER: bool>(v: &Value, out: &mut String) -> Checked<()> {
    match v {
        Value::Unit => out.push_str("undefined"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) if !n.is_finite() => {
            return Err("resource placeholder needs finite numbers".into())
        }
        Value::Number(n) if PLACEHOLDER => {
            out.push_str(&serde_json::to_string(n).map_err(|e| e.to_string())?)
        }
        Value::Number(n) => out.push_str(&exact_plan::bytecode::js_number(*n)),
        exact_plan::str_value!()
            if PLACEHOLDER || v.text().contains(['<', '>', '\u{2028}', '\u{2029}']) =>
        {
            out.push_str(&quote(v.text()));
        }
        exact_plan::str_value!() => exact_plan::value::quote_json(v.text(), out),
        Value::Option(None) => out.push_str("null"),
        Value::Option(Some(inner)) => return push_js_value::<PLACEHOLDER>(inner, out),
        Value::List(items) | Value::Record(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                push_js_value::<PLACEHOLDER>(item, out)?;
            }
            out.push(']');
        }
    }
    Ok(())
}

pub(crate) fn link_color(plan: &Plan, b: &exact_plan::BindingsRow, tag: &str) -> bool {
    b.id == exact_kernel_style::StyleId::TextColor as u16
        && tag == "a"
        && !matches!(
            crate::lowering::lower(plan, b.expr).map(|e| e.value),
            Ok(crate::lowering::Expr::Text(_))
        )
}
pub(crate) fn live(plan: &Plan, snapshot: bool) -> bool {
    !snapshot
        && (independent_live(plan)
            || crate::window_mode::enabled(plan)
            || extended_events(plan) && !active::form(plan)
            || active::needs_turns(plan))
}
fn extended_events(plan: &Plan) -> bool {
    crate::active::events::extended_events(
        plan.view_nodes().map(|(_, node)| node),
        plan.view_handlers().map(|h| h.event),
    )
}
fn independent_turns(plan: &Plan) -> bool {
    !plan.component_defs.is_empty() && crate::projection::nodes::turns(plan)
        || crate::texts::enabled(plan)
        || plan.takes_mouse_record()
        || !plan.mutations.is_empty()
        || plan.facts.replies.enabled()
        || !plan.resource_pages.is_empty()
        || crate::list_window::enabled(plan)
        || crate::web_persist::has_persisted_slots(plan)
        || crate::app_data::esm::enabled(plan)
        || plan.facts.modules.file_picker
        || crate::derive::needs_transaction(plan)
        || crate::mode::changing(plan)
        || props::live(plan)
        || !crate::wall_time::elements(plan).is_empty()
        || crate::projection::nodes::discrete_control(plan)
        || crate::projection::nodes::controlled(plan)
            && (!plan.resources.is_empty()
                || (!plan.handlers.is_empty() || !plan.timers.is_empty())
                    && !crate::control::admits_text_plan(plan))
        || crate::commands::enabled(plan)
        || plan
            .view_handlers()
            .any(|h| crate::events::key_record(plan, &h))
        || crate::drawing::Drawings::any_surface(plan)
        || crate::active::events::hover(plan)
        || crate::admission::clock::enabled(plan)
        || crate::admission::clock::action_clock(plan)
        || !plan.list_maxima.is_empty()
            && crate::active::writable(plan)
                .iter()
                .any(|&id| crate::list_maximum::contains(plan, plan.slots[id as usize].ty))
        || active::changing_regions(plan)
        || grouped::changing(plan)
}
pub(crate) fn ordinary_live(plan: &Plan) -> bool {
    independent_live(plan) || extended_events(plan)
}
pub(crate) fn independent_live(plan: &Plan) -> bool {
    independent_turns(plan)
        || !plan.resources.is_empty()
        || crate::routes::enabled(plan)
        || crate::active::events::reach::enabled(plan)
}
/// Whether the page runs each action as a transactional turn (several writes, forced refreshes,
/// failures with a reason): mutations, deadlines, list edges, GraphQL reads and web sign-in.
pub(crate) fn transactional(plan: &Plan) -> bool {
    *plan
        .facts
        .transactional
        .get_or_init(|| transactional_fact(plan))
}
pub(crate) fn has_live_style(plan: &Plan) -> bool {
    plan.view_bindings().any(|b| {
        crate::bindings::styles::live_choice(plan, &b) || crate::bindings::live_length(plan, &b)
    })
}
fn transactional_fact(plan: &Plan) -> bool {
    // Components, mutations and page requests need turns without scanning command roots.
    independent_turns(plan)
        || crate::height_drag::releases(plan)
        || plan.facts.local_turn()
        || crate::window_mode::enabled(plan)
        || extended_events(plan)
        // A live page without turns gets the resource script, which has no writer for a control.
        // A list with `virtualized` makes a page live on its own.
        || (crate::projection::nodes::controlled(plan)
            && (!crate::control::admission::outside(plan)
                || crate::active::events::reach::enabled(plan)))
        || sources::platforms(plan)
        || crate::admission::auth::declared(plan)
        || sources::keyed(plan)
        || plan
            .resources
            .iter()
            .any(|r| sources::graphql(plan).any(|name| name == plan.str(r.source)))
        || plan
            .slots
            .iter()
            .any(|s| s.owner.is_some() && sources::delayed(plan, s))
        || plan.view_handlers().any(|h| {
            use exact_plan::EventKind::{Navigate, Reachend};
            matches!(h.event, Reachend | Navigate)
        })
        || active::needs_turns(plan)
}
pub(crate) use crate::mutation::guarded;
#[path = "sources.rs"]
pub(crate) mod sources;
pub(crate) use sources::decode;
/// Match JSON.stringify for the three Contract key types, including exponent notation.
pub(crate) fn row_key(key: &exact_plan::Value) -> String {
    match key {
        exact_plan::Value::Number(n) if n.is_finite() => exact_core_eval::format_number(*n),
        exact_plan::Value::Bool(b) => b.to_string(),
        _ => serde_json::to_string(&key.as_str()).unwrap(),
    }
}

/// The patcher of a page without a session finds published elements by key on its first render.
pub(crate) fn adopts_by_key(plan: &Plan, development: bool) -> bool {
    let session = if crate::routes::enabled(plan) {
        crate::routes::stateful(plan)
    } else {
        transactional(plan)
    };
    !(development || session)
}

/// The patcher matches siblings by key. Only an intervening element gives a list its own scope.
pub(crate) fn row_suffix<'a>(
    plan: &Plan,
    mut k: String,
    steps: impl IntoIterator<Item = SsrOccurrence<'a>>,
) -> String {
    use std::fmt::Write;
    for step in steps {
        match step {
            SsrOccurrence::Component(id) => write!(k, ":u{}", id.0).unwrap(),
            SsrOccurrence::Row(region, key, ordinal) => {
                if !crate::viewport_list::nested_each(plan, region.0 as usize) {
                    k.clear();
                    write!(k, "r{}", region.0).unwrap();
                }
                write!(k, ":{}:{ordinal}", row_key(key)).unwrap();
            }
            SsrOccurrence::Fill(slot, shown) => {
                if plan.keyed_fills().contains(&plan.component_slot(slot).def) {
                    k = row_suffix(plan, k, shown);
                    write!(k, ":s{}", slot.0).unwrap();
                }
            }
        }
    }
    k
}

pub(crate) fn key_expr(plan: &Plan, code: Code, scope: &Scope) -> Checked<String> {
    let value = lower(plan, code, scope)?;
    Ok(if guarded(plan, Some(code)) {
        plan.facts.expr_finite.set(true);
        format!("finite({value},'key')")
    } else {
        value
    })
}
pub(crate) fn children(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
) -> Checked<String> {
    view(plan, parent, arm, census, false)
}

pub(crate) fn view(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
    instances: bool,
) -> Checked<String> {
    let mut scope = Scope::at_arm(plan, arm);
    scope.turns = census.development || transactional(plan);
    scope.guarded_resource = !scope.turns && crate::expr::dataset::guarded_dataset_resources(plan);
    scope.flat = plan.facts.flat_view.get();
    scope.instances = instances;
    scope.qualified_keys = repeat_keys_qualified(plan, instances, census.session_selection);
    plan.note_nested_rows(scope.qualified_keys);
    let split = crate::routes::split::active(plan, census);
    scope.root_text =
        scope.flat && instances && !split && arm.is_none() && range_rows::root_text(plan);
    nested(plan, parent, arm, census, &scope, split)
}

pub(crate) use crate::resource_heading::{navigation_shell, outlet_key, pane_inputs};

// Only the traversal keeps a frame per view site. Finish lowering bindings before
// descending and format the parent row after its children have registered their helpers.
fn nested(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
    scope: &Scope,
    split: bool,
) -> Checked<String> {
    let view = View {
        plan,
        parent,
        arm,
        scope,
        split,
    };
    let mut rows = Vec::new();
    let lazy_window = nodes(view, census, &mut rows)?;
    if let Some(body) = view_arms::regions(view, census, lazy_window, &mut rows)? {
        return Ok(body);
    }
    finish(view, census, rows, lazy_window.is_some())
}

#[derive(Clone, Copy)]
struct View<'a> {
    plan: &'a Plan<'a>,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    scope: &'a Scope,
    split: bool,
}

type Rows = Vec<(u32, String)>;

fn nodes(
    view: View<'_>,
    census: &mut Census,
    rows: &mut Rows,
) -> Checked<Option<crate::list_window::Window>> {
    let View {
        plan,
        parent,
        arm,
        scope,
        split,
    } = view;
    let ink_reach = plan
        .facts
        .ink_boundaries
        .get_or_init(|| mode::ink_reach(plan))
        .as_ref()
        .map_err(Clone::clone)?;
    let prefix = census.fragment_mode.as_deref().unwrap_or("--exact-mode-");
    let ink = &format!("{prefix}c");
    let outlet_code = outlet_key(plan);
    let outlet_literal =
        outlet_code.and_then(|code| crate::routes::split::literal_value(plan, code));
    let outlet = outlet_code.map_or(Ok(String::new()), |code| expr(plan, code))?;
    let document_root = crate::mode::dom_parent(plan, parent, arm).is_none();
    let context = NodeContext {
        view,
        ink_reach,
        ink,
        outlet: &outlet,
        outlet_literal,
        document_root,
    };
    for (id, node) in plan.nodes_at(parent, arm) {
        let part = grouped::part(plan, id);
        if keep_static(plan, id) && !grouped::needs_rows(plan, id) {
            plan.facts.live_rows.borrow_mut().kept = true;
            let prefix = if part.wrapper.is_some() { 'g' } else { 'n' };
            rows.push((node.order, format!("{{key:'{prefix}{id}',keep:1}}")));
            continue;
        }
        // Match in place to avoid extra copies of the pending row in debug builds.
        match context.project(census, id, node, part) {
            Err(why) => return Err(why),
            Ok((node_scope, content, finish)) => {
                let inner_scope = node_scope.as_ref().unwrap_or(scope);
                let content = match content {
                    Some(value) => Content::Inline(value),
                    None => Content::Children(nested(
                        plan,
                        Some(NodesId(id as u32)),
                        node.arm,
                        census,
                        inner_scope,
                        split,
                    )?),
                };
                if let Some(row) = finish(census, inner_scope, content)? {
                    rows.push((node.order, row));
                }
            }
        };
    }
    Ok(scope
        .flat
        .then(|| crate::list_window::lazy_parent(plan, parent, !outlet.is_empty()))
        .flatten())
}

struct NodeContext<'a> {
    view: View<'a>,
    ink_reach: &'a [mode::Ink],
    ink: &'a str,
    outlet: &'a str,
    outlet_literal: Option<&'a str>,
    document_root: bool,
}

enum Content {
    Inline(String),
    Children(String),
}

impl<'a> NodeContext<'a> {
    fn project(
        &self,
        census: &mut Census,
        id: usize,
        node: exact_plan::NodesRow,
        part: grouped::Part,
    ) -> Checked<(
        Option<Scope>,
        Option<String>,
        impl FnOnce(&mut Census, &Scope, Content) -> Checked<Option<String>> + 'a,
    )> {
        let Self {
            view,
            ink_reach,
            ink,
            outlet,
            outlet_literal,
            document_root,
        } = *self;
        let View {
            plan, scope, split, ..
        } = view;
        let shape = plan
            .facts
            .shapes
            .get()
            .and_then(|shapes| shapes.site(id).map(|site| (shapes, site)));
        let (row_plan, node_scope) =
            crate::binding_elide::enter_row(plan, id, shape.is_some(), scope, census.development)?;
        let inner_scope = node_scope.as_ref().unwrap_or(scope);
        let node_site = id;
        let row_markup = crate::markup::row::children(plan, census, id, scope);
        let node_id = NodesId(id as u32);
        let retained_modes = mode::retained(plan);
        let folded = crate::mode::folded(plan, node_id);
        let boundary = folded.is_none() && mode::has_pin(plan, node_id);
        let (mode, tuples) = match folded {
            Some(tuple) => (String::new(), [tuple].into()),
            None => crate::mode::view_mode(plan, node_id, scope)?,
        };
        census.take(
            format!("node:{id}"),
            crate::active::events::reach::admit(plan, id),
            (),
        );
        let element_result = crate::projection::nodes::plan_element_in(plan, &node, Some(scope));
        let invalid_element = element_result.is_err();
        let (element, namespace) = census.take(
            format!("node:{id}"),
            element_result,
            ("div".into(), crate::projection::nodes::HTML),
        );
        let heading = census.take(
            format!("node:{id}"),
            crate::resource_heading::heading_tag(plan, &node, scope),
            None,
        );
        let is_heading = heading.is_some();
        let mut element = heading.unwrap_or(element);
        let text = |n: &exact_plan::NodesRow| n.node_type == NodeType::Text as u8;
        let run = text(&node) && mode::parent(plan, &node).is_some_and(|p| text(&plan.node(p)));
        if run {
            let tag = crate::projection::nodes::inline_run(
                &element,
                crate::plan::first_prop(plan, &node, PropId::Href).is_some(),
            );
            if tag != element {
                element = tag.to_owned();
            }
        }
        let tag = element.as_str();
        census.input |= (tag == "input" && node.node_type != NodeType::Control as u8
            || matches!(tag, "select" | "input")
                && plan
                    .events(&node)
                    .any(|event| event == exact_plan::EventKind::Input))
            && node.handlers.len <= 1;
        census.events_multiple |= node.handlers.len > 1;
        let pressable = node.node_type == NodeType::Pressable as u8 && tag == "button";
        let editable_button = census.edit_scripts.is_some()
            && census.fragment.is_none()
            && tag == "button"
            && mode::style(plan, &node, StyleId::Appearance).is_some();
        census.editable_button_layout |= editable_button;
        let implicit_button = editable_button || shape.is_some() && tag == "button";
        let (mut attrs, mut text, mut press, mut inert) =
            (vec![], None, "null".to_string(), String::new());
        part.live(plan, id, &mut attrs);
        crate::projection::nodes::input_attributes(plan, node_id, tag, |name, value| {
            attrs.push(format!("'{name}':'{value}'"));
        });
        let mut editor = crate::live_replies::editor(plan, id, tag, &mut attrs);
        let mut style_parts = crate::bindings::styles::Parts::default();
        let (mut split_key, mut split_width) = (None, None);
        let form = crate::active::events::form(plan, &node);
        let login = crate::control::submit::live(plan, id, census.fragment.as_deref(), &mut attrs);
        let mut form_attrs = (form && !plan.route_splits.is_empty()).then(Vec::new);
        let mut always_shown = false;
        let (mut presentation, mut modal_key) = (None, String::from("''"));
        let level = shape.map(|(_, site)| site.level);
        let site_expr = || level.map_or_else(|| id.to_string(), |level| format!("s[{level}]"));
        if let Some(name) = census.pointer.marker(id as u32) {
            attrs.push(format!("'{name}':{}", site_expr()));
        }
        let mut pin = String::new();
        if boundary && !mode::attached(plan, node_id) {
            if crate::window_mode::managed_pins(plan) {
                census.mode_children = true;
                let mode =
                    if crate::window_mode::floating_pins(plan) && mode::fixed_pin(plan, node_id) {
                        census.view_functions.constant(&mode, None)
                    } else {
                        mode
                    };
                pin = format!(",mode:{mode}");
            } else {
                attrs.push(format!("'data-exact-mode':{mode}"));
            }
        }
        let pins = crate::mode::attached_children(plan, node_id)
            .into_iter()
            .map(|child| {
                let (tuple, _) = crate::mode::compose(plan, child, scope)?;
                Ok(format!("['n{}'+k,{tuple}]", child.0))
            })
            .collect::<Checked<Vec<_>>>()?;
        let pins = if pins.is_empty() {
            String::new()
        } else {
            census.mode_children = true;
            let inputs = crate::bindings::inputs(plan, crate::mode::inputs(plan, node_id), scope)?;
            let body = format!("[{}]", pins.join(","));
            let value =
                crate::bindings::keep(plan, scope, &format!("'p{id}'"), inputs, &body, census);
            format!(",pins:{value}")
        };
        if plan.facts.authored_tab_keys.contains(&(id as u32)) {
            attrs.push("'data-exact-key':''".into());
        }
        if scope.instances && plan.router.is_some() && crate::routes::entry_frame(plan, &node) {
            attrs.push("'data-route-frame':k".into());
        }
        let mut scroll_frame = String::new();
        let default_css = crate::projection::nodes::default_css(
            NodeType::from_wire(node.node_type).ok_or("node kind beyond the schema")?,
            mode::style(plan, &node, StyleId::OverflowY).is_some(),
        );
        if !default_css.is_empty() {
            style_parts.static_css.push(quote(default_css));
        }
        if node.node_type == NodeType::Head as u8 {
            attrs.push("'data-head':true".into());
        }
        crate::sdui::publish::push_surface_attr(plan, node_site, &mut attrs);
        let demand = &ink_reach[id];
        let has_color = mode::style(plan, &node, StyleId::TextColor)
            .is_some_and(|b| crate::projection::nodes::keep_style(tag, b.id, b.written));
        let implied = demand.reads && !has_color;
        let fallback = if pressable { "unset" } else { "revert-layer" };
        let mut base = String::new();
        if pressable {
            attrs.push("type:\"button\"".into());
            let reset = props::pressable_reset(plan, id);
            base.push_str(if implied {
                reset.strip_suffix("color:inherit;").unwrap()
            } else {
                &reset
            });
        }
        if demand.pin {
            attrs.push(format!("'data-exact-ink':{}", quote(fallback)));
            base.push_str(&mode::boundary_ink(plan, &tuples, ink, fallback, census));
        } else if implied {
            base.push_str(&format!("color:var({ink},{fallback});"));
        }
        if !base.is_empty() {
            style_parts.static_css.push(quote(&base));
        }
        let img_auto = crate::img_dims::auto_css(plan, id, tag);
        if !img_auto.is_empty() {
            style_parts.static_css.push(quote(&img_auto));
        }
        let style_prefix_len = style_parts.static_css.len();
        let omitted_color = census.paint.is_some()
            && census
                .sites
                .get(id)
                .is_some_and(|site| crate::paint_edit::direct_omitted_color(site).is_some());
        let style_site = crate::bindings::styles::Site {
            scope: inner_scope,
            tuples: &tuples,
            tag,
            ink,
            demand,
            node_site,
            shaped: shape.is_some(),
            declares_defaults: is_heading || pressable,
            omitted_color,
            root_background: view.parent.is_none(),
            document_root,
        };
        let label = range_rows::plain_label(plan, node_id, tag);
        for id in node.bindings.iter().chain(label.map(|l| l.text)) {
            let b = plan.binding(id);
            if props::inert_binding(&b)
                || label.is_some_and(|l| l.omits(&b))
                || crate::markup::row::source_binding(row_markup.is_some(), &b)
            {
                census.record(format!("binding {}", id.0), "script");
                continue;
            }
            let site = format!("binding:{}", id.0);
            let emitted = (|| -> Checked<()> {
                if invalid_element && b.id == PropId::ImageSource as u16 {
                    return Ok(());
                }
                // Only the projection that uses the value registers its retained factory.
                let read =
                    |census: &mut Census| census.expression(plan, b.expr, inner_scope, &site);
                let keep = |census: &mut Census, value: String| {
                    if shape.is_some()
                        || crate::leaf_updates::row_covers_value(plan, scope, node_id, &b)?
                    {
                        Ok(value)
                    } else {
                        crate::bindings::value(plan, b.expr, inner_scope, id, value, census)
                    }
                };
                if b.kind == BindingKind::Style {
                    style_site.binding(plan, id, &b, census, &mut style_parts, &mut attrs)?;
                } else if b.kind == BindingKind::Prop {
                    let prop = PropId::from_wire(b.id).ok_or("unknown property")?;
                    if split
                        && prop == PropId::NavigationSplit
                        && crate::routes::split::bound_width(plan, node_site)
                    {
                        let raw = read(census);
                        split_width = Some(keep(census, raw)?);
                    }
                    crate::routes::split::push_placeholder_attr(
                        split, plan, node_site, prop, &mut attrs,
                    );
                    if (prop == PropId::Destructive
                        && census
                            .unreachable_destructive
                            .contains(&NodesId(node_site as u32)))
                        || split && crate::routes::split::owns_property(plan, node_site, prop)
                        || crate::routes::split::default_binding(plan, prop, b.expr)
                    {
                        return Ok(());
                    }
                    if prop == PropId::NavigationPresentation
                        && crate::routes::split::owns_modal_presentation(plan, node_site)
                    {
                        let raw = read(census);
                        presentation = Some(keep(census, raw)?);
                        return Ok(());
                    }
                    let head = (node.node_type == NodeType::Head as u8)
                        .then(|| crate::head::field(prop))
                        .flatten();
                    let nav = matches!(prop, PropId::NavigationKey | PropId::NavigationBack);
                    let inert_key = prop == PropId::NavigationKey
                        && !outlet.is_empty()
                        && crate::routes::split::pane(plan, node_site);
                    let controlled =
                        || crate::projection::nodes::needs_control(plan, node_site, &node);
                    if head.is_none()
                        && !inert_key
                        && (nav
                            && (plan.router.is_some()
                                || crate::routes::joined(plan)
                                || crate::routes::has_navigate_handler(plan))
                            || prop == PropId::Value && tag == "select" && !controlled()
                            || matches!(prop, PropId::SemanticTag | PropId::Fe)
                            || prop == PropId::AccessibilityRole && part.role.is_some()
                            || matches!(
                                prop,
                                PropId::NativeViewModuleName | PropId::NativeViewProps
                            ) && plan.facts.modules.admits_view(plan, &node)
                            || prop == PropId::ListRows && node.node_type == NodeType::List as u8
                            || prop == PropId::Type && matches!(tag, "progress" | "select")
                            || is_heading
                                && matches!(
                                    prop,
                                    PropId::AccessibilityRole
                                        | PropId::AccessibilityHeadingLevel
                                        | PropId::FontShorthand
                                ))
                    {
                        return Ok(());
                    }
                    let inert_prop =
                        matches!(props::disposition(prop), props::Disposition::Inert(_));
                    if props::dataset(&b) {
                        let (value, errors) =
                            crate::expr::dataset::collect_dataset(plan, b.expr, scope);
                        for why in errors {
                            census.refuse(&site, why);
                        }
                        if !census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                            attrs.push(format!("...{}", keep(census, value)?));
                        }
                        return Ok(());
                    }
                    let value = match (shape, prop) {
                        (_, PropId::AccessibilityRole) if tag == "select" => {
                            use crate::projection::nodes;
                            match crate::routes::split::literal_value(plan, b.expr) {
                                Some(nodes::SELECT_ROLE) => return Ok(()),
                                Some(_) => read(census),
                                None => nodes::live_select_role(plan, b.expr, inner_scope)?,
                            }
                        }
                        (Some(_), PropId::TestId) => "s[4]".into(),
                        (Some((shapes, site)), PropId::Text) => {
                            shapes.text(site, census.development)
                        }
                        _ if inert_prop => String::new(),
                        _ => read(census),
                    };
                    if census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                        return Ok(());
                    }
                    if let Some(field) = head {
                        let value = crate::head::expression(plan, prop, value)?;
                        attrs.push(format!("'data-head-{field}':{}", keep(census, value)?));
                    } else if inert_key {
                        if let Some(index) = crate::route_scroll::frame(plan, b.expr, scope) {
                            scroll_frame = format!(",scrollFrame:items[{index}][0]");
                        }
                        let value = keep(census, value)?;
                        inert = format!(",inert:{value}!=={outlet}");
                        always_shown = outlet_literal.is_some_and(|key| {
                            crate::routes::split::literal_value(plan, b.expr) == Some(key)
                        });
                        if split {
                            let attrs = form_attrs.as_mut().unwrap_or(&mut attrs);
                            attrs.push(format!("'data-route-top':{value}==={outlet}"));
                            if !plan.route_splits.is_empty() {
                                attrs.push(format!("'data-exact-visit':{value}"));
                            }
                            modal_key = value.clone();
                            if crate::routes::split::pane_width(plan, node_site, attrs) {
                                split_key = Some(value.clone());
                            }
                        }
                        if crate::routes::joined(plan) && !split && split_key.is_none() {
                            attrs.push(crate::routes::pane_attr(
                                plan,
                                node_site,
                                &format!("{value}!=={outlet}"),
                            ));
                        }
                    } else if matches!(prop, PropId::Atoms | PropId::AtomFaces) {
                        editor.push_str(&format!(",{}:{}", prop.name(), keep(census, value)?));
                    } else if prop == PropId::Text {
                        text = Some(keep(census, value)?);
                    } else if !(prop == PropId::AccessibilityRole
                        && ((pressable || implicit_button && !b.written) && value == r#""button""#
                            || node.node_type == NodeType::Control as u8
                                && value == r#""progressbar""#)
                        || props::omitted(prop, &value)
                            && !(prop == PropId::Checked && controlled()))
                    {
                        let expr = props::expression_scoped(
                            plan,
                            node_site,
                            prop,
                            b.expr,
                            &value,
                            tag,
                            namespace,
                            scope,
                            || keep(census, value.clone()),
                        )?;
                        if tag == "img" && prop == PropId::Loading {
                            attrs.insert(0, expr);
                        } else {
                            attrs.push(expr);
                        }
                    }
                } else {
                    return Err("resource binding projection".into());
                }
                Ok(())
            })();
            census.take(&site, emitted, ());
            if census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                continue;
            }
            let key = format!("binding {}", id.0);
            if !census.drops(&key) {
                census.record(key, "script");
            }
        }
        let control = crate::control::row_kind(plan, id, &node);
        if crate::control::readonly(plan, id, &node) {
            attrs.push("readonly:''".into());
        }
        let crate::bindings::styles::Parts {
            static_css: styles,
            live_css: mut live_style_pairs,
            declared,
            tokens,
            link_ink,
            paint_parts,
        } = style_parts;
        live_style_pairs.sort_by_key(|(style_id, _)| *style_id);
        let live_styles: Vec<String> = live_style_pairs.into_iter().map(|(_, s)| s).collect();
        if census.control_paint.contains_key(&id) {
            attrs.push(format!("'data-exact-control':'{id}'"));
        }
        let layout = census
            .layout_defaults
            .mark(tag, is_heading, pressable, declared);
        if let Some(marker) = layout.filter(|_| !editable_button) {
            attrs.push(format!("'data-exact-layout':'{marker}'"));
        }
        let kind = props::literal(plan, id, PropId::Type);
        if control == 1
            && kind.as_deref() == Some("checkbox")
            && !props::has_prop(plan, id, PropId::Checked)
        {
            attrs.push("checked:null".into());
        }
        if props::stepped_range(plan, id) {
            attrs.retain(|a| !a.starts_with("min:"));
            attrs.insert(0, format!("min:{}", props::range_min(plan, id, scope)?));
        }
        if kind.as_deref() == Some("range") {
            attrs.sort_by_key(|a| usize::from(a.starts_with("value:")));
        }
        let mut choice = String::new();
        if let Some(site) = census.sites.get_mut(id) {
            if let Some(selection) = crate::provenance::selection_expression(
                plan,
                census.selections.as_ref().expect("development sites"),
                id,
                scope,
            )? {
                if retained_modes {
                    choice = format!(",selection:()=>{selection}");
                } else {
                    attrs.push(format!("'data-selection':{selection}"));
                }
            }
            attrs.push(format!("'data-site':{}", site_expr()));
            // Each development view emits every route arm. Its fixed styles, token names
            // and layout markers belong to the plan. Selection expressions use this scope.
            if census.inspector.is_none() {
                if editable_button {
                    site["button_layout"] = serde_json::json!(layout);
                }
                if let Some(tuple) = folded.filter(|_| !tokens.is_empty() && retained_modes) {
                    site["tuple"] = crate::mode::words(plan, tuple).join(" ").into();
                }
                site["site"]["tokens"] = serde_json::json!(tokens.into_iter().collect::<Vec<_>>());
                let mut css = String::new();
                let mut parts = Vec::new();
                let mut paint_parts = paint_parts.into_iter().peekable();
                for (index, part) in styles.iter().enumerate() {
                    if let Ok(part) = serde_json::from_str::<String>(part) {
                        let start = css.len();
                        css.push_str(&part);
                        if let Some((binding, _)) = paint_parts.next_if(|(_, part)| *part == index)
                        {
                            parts.push((binding, start..css.len()));
                        }
                    }
                }
                if let Some(paint) = &mut census.paint {
                    paint.record(
                        id,
                        crate::paint_edit::Record {
                            css: css.clone(),
                            parts,
                        },
                        omitted_color,
                    );
                }
                census.styles.insert(id, css);
            }
            let suffix = link_ink.into_iter().chain(live_styles).collect::<Vec<_>>();
            attrs.push(format!(
                "style:{}",
                if suffix.is_empty() {
                    "''".into()
                } else {
                    suffix.join("+")
                }
            ));
        } else {
            crate::css_sheet::Sheet::emit_js_style_attrs(
                plan,
                id,
                tag,
                census,
                styles,
                style_prefix_len,
                live_styles,
                &mut attrs,
            );
        }
        let mut handlers = Vec::new();
        let mut mounted_action = None;
        let window = crate::list_window::pitch(plan, node_id);
        for id in node.handlers.iter() {
            use exact_plan::EventKind;
            let h = plan.handler(id);
            if plan.facts.cold_region.is_some() && h.event == EventKind::Navigate {
                continue;
            }
            if tag == "a" && crate::snapshot::navigation(plan, node_id, true) {
                let key = format!("handler {}", id.0);
                if !census.drops(&key) {
                    census.record(key, "markup");
                }
                census.emitted_handlers += 1;
                continue;
            }
            if plan.takes_tap_position(&h) {
                attrs.push("'data-exact-tap':''".into());
            }
            let site = format!("handler:{}", id.0);
            let mut action_scope = scope.clone();
            action_scope.gesture = matches!(h.event, EventKind::Press | EventKind::Submit)
                && !crate::control::gesture_values::slots(plan).is_empty();
            let (mut body, captures_row) =
                crate::commands::handler_body(plan, census, &action_scope, id, node_id, &site);
            let in_window = match h.event {
                EventKind::Reachstart => window.is_some(),
                EventKind::Intersect => crate::list_window::owns_intersection(plan, &node),
                _ => false,
            };
            let routed_input =
                scope.instances && plan.facts.route_inputs.contains(&(id.0 as usize));
            // A lowered input runs as a press. Its action still takes the control's value.
            let delivered = if routed_input {
                EventKind::Input
            } else {
                h.event
            };
            let event = match crate::active::events::admit_for(delivered, in_window) {
                Ok(mut event)
                    if node.node_type == NodeType::Image as u8 && h.event == EventKind::Error =>
                {
                    event.carried = crate::active::events::Carried::ImageError;
                    event
                }
                Ok(event) if node.node_type == NodeType::Video as u8 => {
                    census.media.recorded.player_event(event)
                }
                Ok(event) if node.node_type == NodeType::Control as u8 => {
                    let kind = props::literal(plan, node_site, PropId::Type).unwrap_or_default();
                    crate::active::events::on_control(event, &kind)
                }
                Ok(event) => event,
                Err(why) => {
                    census.refuse(&site, why);
                    continue;
                }
            };
            let link = tag == "a" && h.event == EventKind::Press;
            if link && plan.router.is_some() {
                if plan.facts.route_options.client_shell {
                    body.insert_str(0, &format!("if({})e.preventDefault();", plain_link(plan)));
                } else if census.development {
                    body.insert_str(0, &crate::routes::dev_link_press(plan));
                }
            }
            let extra = crate::active::events::extended(h.event);
            if plan.view_event_name(&h).is_none()
                && (extra || matches!(h.event, EventKind::Press | EventKind::Input))
            {
                let authored = h.args.len as usize;
                let count = (plan.action(h.action).params.len as usize)
                    .checked_sub(authored)
                    .ok_or("event arguments exceed action parameters")?;
                let values = crate::active::events::arguments(
                    event,
                    count,
                    event.carried == crate::active::events::Carried::Scroll && window.is_some(),
                )?;
                let prefix = values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("const p{}={v};", authored + i))
                    .collect::<String>();
                body = prefix + &body;
            }
            let mode_arg = crate::window_mode::argument(plan);
            press = if let Some((shapes, _)) = shape {
                mounted_action = Some(shapes.action(&h, &body, mode_arg));
                "shapeDoor".into()
            } else {
                body = census
                    .view_functions
                    .hoist_action(plan, &action_scope, &h, body)?;
                body = crate::expr::event_arguments(plan, census, &action_scope, &h, &site, body);
                let mut turn = crate::routes::slide::handler(plan, &h, mode_arg, &body, link);
                if census.data_regions && link {
                    turn = format!("/*split-blur{{*/if(/*}}split-blur*/{turn}/*split-blur{{*/==='Deferred'&&{})e.preventDefault();/*}}split-blur*/", plain_link(plan));
                }
                if !(census.development || transactional(plan)) {
                    if scope.guarded_resource
                        || guarded(plan, None)
                        || crate::mutation::can_cycle_gates(plan)
                        || scope.instances
                            && crate::routes::wrap_direct_handlers(plan, census.development)
                    {
                        // The control writer settles a field whose edit this turn refuses.
                        format!("e=>{{e.stopPropagation();{turn}}}")
                    } else {
                        format!("e=>{{e.stopPropagation();{body}gates();render()}}")
                    }
                } else {
                    let control_result = matches!(h.event, EventKind::Input | EventKind::Change)
                        && !crate::control::admission::outside(plan);
                    if control_result {
                        crate::control::admission::writer();
                    }
                    let turn = crate::commands::menu_turn(plan, h.event, turn);
                    let stop = if crate::commands::handles_key(plan, &h) {
                        ""
                    } else {
                        "e.stopPropagation();"
                    };
                    let answers = matches!(
                        h.event,
                        EventKind::Reachstart | EventKind::Reachend | EventKind::Hover
                    );
                    let result = pick(control_result || answers, "return ");
                    format!("e=>{{{stop}{result}{turn}}}")
                }
            };
            if captures_row {
                press = format!("(($ids)=>{press})($ids.slice())");
            }
            press = crate::modules::handler(plan, &h, event, press)?;
            if node.handlers.len > 1 {
                handlers.push(format!(
                    "{{press:{press}{}}}",
                    crate::active::events::event_field(h.event)
                ));
            }
            let key = format!("handler {}", id.0);
            if !census.drops(&key) {
                census.record(key, "script");
            }
        }
        if let Some(value) = presentation {
            attrs.push(crate::routes::split::modal_attrs(
                &value,
                &modal_key,
                props::has_prop(plan, id, PropId::AccessibilityRole),
            ));
        }
        let shell = !outlet.is_empty() && navigation_shell(plan, node_id);
        if let Some(window) = window {
            census.list_windows.include(window);
            if !props::has_prop(plan, id, PropId::AccessibilityRole) {
                attrs.push("role:'list'".into());
            }
        }
        let content = if let Some(row) = row_markup {
            Some(row)
        } else if let Some(markup) = crate::static_pages::live_node_markup(plan, id, census)? {
            census.layout_defaults.markdown.include(&markup);
            Some(format!("children:{}", markup.rows(id)))
        } else {
            text.map(|t| crate::live_replies::content(plan, id, t))
        };
        let finish = move |census: &mut Census, inner_scope: &Scope, content| {
            let tag = element.as_str();
            let mut shell_children = None;
            let content = match content {
                Content::Inline(content) => content,
                Content::Children(children) => {
                    let children =
                        crate::drawing::children(plan, &node, id, scope, census, children);
                    let children = if tag == "select" {
                        format!(
                            "[{{tag:'option',key:'b{id}'+k,attrs:{{'data-control-blank':'',role:'none',hidden:'',disabled:''}},text:''}},...{children}]"
                        )
                    } else {
                        children
                    };
                    let children = if tag == "select" || boundary {
                        crate::bindings::options(plan, id, scope, children, census)?
                    } else {
                        children
                    };
                    let children = if shell {
                        shell_children = Some(children);
                        inert = ",inert:children.every(row=>row.inert===true)".into();
                        if crate::routes::joined(plan) {
                            attrs.push(crate::routes::pane_attr(
                                plan,
                                id,
                                "children.every(row=>row.inert===true)",
                            ));
                        }
                        if split {
                            let top = if crate::viewport_list::enabled(plan) {
                                crate::viewport_list::TOP
                            } else {
                                "row.attrs['data-route-top']===true"
                            };
                            attrs.push(format!("'data-route-top':children.some(row=>{top})"));
                        }
                        "children".into()
                    } else {
                        children
                    };
                    let children = match props::binding(plan, id, PropId::Virtualized) {
                        Some(b)
                            if window.is_some() || !crate::list_window::styles_rows(plan, b) =>
                        {
                            children
                        }
                        Some(b) => {
                            let enabled = lower(plan, b.expr, scope)?;
                            let estimate = props::binding(plan, id, PropId::EstimatedItemHeight)
                                .map(|b| lower(plan, b.expr, scope))
                                .transpose()?
                                .unwrap_or("32".into());
                            if crate::viewport_list::enabled(plan) {
                                format!(
                                    "viewportStyleRows({children},({enabled})?'content-visibility:auto;contain-intrinsic-size:auto '+({estimate})+'px;flex-shrink:0;':'')"
                                )
                            } else {
                                format!(
                                    "{children}.map(row=>({{...row,attrs:{{...row.attrs,style:(row.attrs.style||'')+(({enabled})?'content-visibility:auto;contain-intrinsic-size:auto '+({estimate})+'px;flex-shrink:0;':'')}}}}))"
                                )
                            }
                        }
                        None => {
                            if shell {
                                children
                            } else {
                                crate::bindings::hidden(
                                    plan,
                                    id,
                                    scope,
                                    if always_shown { "" } else { &inert },
                                    split_key.is_some(),
                                    children,
                                    census,
                                )?
                            }
                        }
                    };
                    if let Some(key) = &split_key {
                        let media = split_width
                            .as_ref()
                            .map_or("&&routeSplitMedia.matches", |_| "");
                        format!(
                            "...routeSplitView('s{id}'+k,{key}==={outlet}||splitActive{media},shown=>{children})"
                        )
                    } else {
                        format!("children:{children}")
                    }
                }
            };
            census.emitted_handlers += if node.handlers.len > 1 {
                handlers.len()
            } else {
                usize::from(press != "null")
            };
            let interaction = if let Some(action) = mounted_action {
                format!(",press:{press},action:{action},site:s,instance:k")
            } else if node.handlers.len > 1 {
                format!(",events:[{}]", handlers.join(","))
            } else if node.handlers.len == 0 && press == "null" {
                String::new()
            } else if scope.shared_press {
                format!(",press:{}", census.shared_press(id, &press))
            } else {
                format!(",press:{press}")
            };
            let event = node
                .handlers
                .iter()
                .next()
                .filter(|id| {
                    node.handlers.len == 1 && !plan.facts.route_inputs.contains(&(id.0 as usize))
                })
                .map(|id| plan.handler(id).event)
                .filter(|kind| {
                    crate::active::events::extended(*kind)
                        || (*kind == exact_plan::EventKind::Press
                            && ((node.node_type == NodeType::Control as u8
                                && matches!(tag, "input" | "select"))
                                || plan.facts.modules.admits_view(plan, &node)))
                        || (*kind == exact_plan::EventKind::Input
                            && (!(census.development || transactional(plan))
                                || crate::modules::is_file_input(plan, id, &node)))
                })
                .map(crate::active::events::event_field)
                .unwrap_or_default();
            let fields = range_rows::fields(census, scope, id, level, &attrs);
            let pane = form_attrs.filter(|attrs| !attrs.is_empty());
            let form_inert = optional(pane.is_some(), || std::mem::take(&mut inert));
            let split_row = split_key.as_ref().map_or("", |_| ",split:splitActive");
            let window = window
                .map(|window| window.row_fields(plan, scope))
                .transpose()?
                .unwrap_or_default();
            let focus = crate::focus::row(plan, id);
            let media = crate::media::row_field(plan, &node, inner_scope)?;
            let native_view = crate::modules::view_row_field(plan, &node, inner_scope)?;
            let namespace_field = optional(namespace == crate::projection::nodes::SVG, || {
                props::artwork::namespace(namespace, &node, census.defer_art)
            });
            let row = format!(
                "{{tag:'{tag}'{namespace_field}{},{fields},{content}{interaction}{event}{inert}{split_row}{scroll_frame}{choice}{pins}{pin}{window}{focus}{media}{native_view}{editor}}}",
                ["", ",control:1", ",control:2"][control as usize]
            );
            let row = props::artwork::wrap(plan, &node, row);
            let row = crate::routes::split::pane_row(row, split_key, split_width);
            let row = match shell_children {
                Some(children) if scope.flat => {
                    let env = crate::shapes::environment(plan, scope);
                    let mut params = vec!["children".to_owned(), "k".to_owned()];
                    params.extend(env);
                    let factory = census
                        .view_functions
                        .declare(&params.join(","), &format!("return {row}"));
                    format!("{factory}({children},{})", params[1..].join(","))
                }
                Some(children) => format!("((children)=>({row}))({children})"),
                None => row,
            };
            let row = if form {
                crate::control::submit::form_row(id, row, pane, &form_inert, login)
            } else {
                row
            };
            let row = part.wrap(plan, id, row);
            if let Some((shapes, site)) = shape {
                return Ok(shapes.row(site, row));
            }
            Ok(Some(match row_plan {
                Some(rp) => crate::binding_elide::row_with(plan, id, scope, rp, row, census)?,
                None => row,
            }))
        };
        Ok((node_scope, content, finish))
    }
}

fn finish(
    view: View<'_>,
    census: &mut Census,
    mut rows: Rows,
    lazy_window: bool,
) -> Checked<String> {
    let View {
        plan,
        parent,
        arm,
        scope,
        split,
    } = view;
    for (use_idx, u) in plan.uses_at(parent, arm) {
        let call = crate::component_factories::emit_use_call(
            plan,
            exact_plan::ComponentUsesId(use_idx as u32),
            scope,
            census,
            split,
            |plan, def_arm, census, def_scope, split| {
                nested(plan, None, Some(def_arm), census, def_scope, split)
            },
        )?;
        rows.push((u.order, call));
    }
    for (id, sl) in plan.slots_at(parent, arm) {
        let key = crate::component_factories::fill_key(plan, census, scope, id);
        rows.push((sl.order, format!("...($s?$s({key}):[])")));
    }
    rows.sort_by_key(|r| r.0);
    let root = parent.is_none() && arm.is_none();
    let rows = rows.into_iter().map(|r| r.1).collect::<Vec<_>>().join(",");
    let initializers = if let Some(owner) = arm.filter(|_| parent.is_none()) {
        view_arms::initializers(plan, owner, census, scope)
    } else if root
        && plan
            .slots
            .iter()
            .any(|s| s.owner.is_none() && sources::delayed(plan, s))
    {
        vec!["initialize()".into()]
    } else {
        Vec::new()
    };
    if !initializers.is_empty() {
        return Ok(format!("({},[{rows}])", initializers.join(",")));
    }
    Ok(if lazy_window && rows.starts_with("windowEach(") {
        rows
    } else {
        format!("[{rows}]")
    })
}

pub(crate) fn slots<'a>(plan: &'a Plan) -> &'a [u32] {
    if let Some(cold) = &plan.facts.cold_region {
        &cold.slots
    } else {
        &active::reached(plan).slots
    }
}
pub(crate) const RUNTIME: &str = include_str!("resource.js");
pub(crate) use range_rows::each_runtime;

pub(crate) use sources::request_mount;

pub(crate) fn runtime(simple_get: bool, dependent: bool, reask: bool) -> String {
    use crate::routes::select_template;
    let source = select_template(RUNTIME, "simple-get", simple_get);
    let source = select_template(&source, "dependent", dependent);
    select_template(&source, "reask", reask)
}

pub(crate) fn script(plan: &Plan, page: &mut Page, census: &mut Census) -> Checked<()> {
    if crate::routes::enabled(plan) || census.development && plan.router.is_some() {
        return crate::routes::script(plan, page, census);
    }
    if !adopts_by_key(plan, census.development) {
        return crate::mutation::script(plan, page, census, census.development, None);
    }
    if plan.router.is_some() || !plan.mutations.is_empty() {
        return Err("resource routes or mutations".into());
    }
    let mut js = crate::expr::SCRIPT_START.to_owned();
    js.push_str("const r=document.currentScript.parentElement;");
    let extended = sources::extended(plan);
    let maximum_start = js.len();
    for (id, index) in slots(plan).iter().enumerate() {
        census.record(format!("slot {index}"), "script");
        let init = sources::initial(plan, *index, census);
        js.push_str(&format!("let s{id}={init};"));
    }
    if let Some(initializers) = sources::root_initializers(plan, census) {
        js.push_str(&initializers);
    }
    if extended {
        js.push_str(&sources::helpers(plan));
    }
    js.push_str("function scalar(v,t){if(typeof v!==t||(t==='number'&&!Number.isFinite(v)))throw Error('shape');return v}function array(v){if(!Array.isArray(v))throw Error('shape');return v}");
    js.push_if(!extended && sources::has_record(plan), "function record(v,f){if(!v||typeof v!=='object'||Array.isArray(v))throw Error('shape');return f.map(([n,d])=>{if(!Object.hasOwn(v,n))throw Error('shape');return d(v[n])})}");
    let fetches = plan
        .resources
        .iter()
        .map(|r| {
            plan.fetch_named(plan.str(r.source))
                .ok_or("resource needs a declared source")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let simple_get = fetches.iter().all(|f| {
        plan.str(f.method) == "GET" && plan.str(f.body).is_empty() && !sources::carried(plan, f)
    });
    js.push_str("const resources=[");
    for (id, (r, fetch)) in plan.resources.iter().zip(fetches).enumerate() {
        let initial = sources::resource(plan, r)?;
        if fetch.params.len != r.args.len {
            return Err("resource source argument count".into());
        }
        let request = if sources::carried(plan, fetch) || !plan.str(fetch.body).is_empty() {
            let args = sources::arguments(plan, r)?;
            format!("request:()=>({})([{args}])", sources::request(plan, fetch)?)
        } else {
            let mut url = plan.str(fetch.url).to_string();
            for ((name, _), arg) in plan.fetch_parts(fetch.params).zip(r.args.iter()) {
                let arg = crate::lowering::lower(plan, plan.arg(arg).expr)?;
                let crate::lowering::Expr::Text(value) = arg.value else {
                    return Err("resource request needs constant string arguments".into());
                };
                let encoded = exact_data_seam::fetch_template::encode(&value);
                url = url.replace(&format!("{{{name}}}"), &encoded);
            }
            let url = quote(&url);
            if simple_get {
                format!("url:{url}")
            } else {
                let method = quote(plan.str(fetch.method));
                format!("request:()=>({{method:{method},url:{url},body:'',headers:[]}})")
            }
        };
        let gate = r
            .gate
            .iter()
            .map(|a| expr(plan, plan.arg(a).expr))
            .collect::<Checked<Vec<_>>>()?;
        // An absent gate state is unevaluated; false is the engine's sleeping state.
        let source = optional(extended || !plan.refusals.is_empty(), || {
            format!("source:{},", quote(plan.str(r.source)))
        });
        js.push_str(&format!("{{{source}value:{initial},pending:false,failed:false,failure:null,gate:{},decode:v=>{},{request}}},",crate::mutation::resource_gate(&gate,&initial),decode(plan,r.ty,&sources::selected(plan,fetch.pointer,"v"),extended.then(|| plan.str(r.name)))?));
        let key = format!("resource {id}");
        if !census.drops(&key) {
            census.record(key, "script");
        }
    }
    let guarded = guarded(plan, None) || crate::expr::dataset::guarded_dataset_resources(plan);
    // A resource gate that can feed itself settles inside a turn, as arithmetic does.
    let dependent = crate::mutation::can_cycle_gates(plan);
    let turned = guarded || dependent;
    js.push_str(if turned {
        "];const k='';const view=()=>"
    } else {
        "];const k='';function render(){patch(r,"
    });
    let view_body = children(plan, None, None, census)?;
    census.emitted_component_defs.clear();
    let view_fns = census.view_functions.take();
    js.push_str(&view_body);
    js.push_str(if turned { ";" } else { ")} " });
    js.push_str(&view_fns);
    let mut template = runtime(simple_get, dependent, turned || sources::can_reask(plan));
    if active::focus_placement(plan) {
        use crate::control_emission::{FOCUSED_CURSOR, FOCUSED_PLACEMENT, ROW_PLACEMENT};
        template.patch("let cursor=parent.firstElementChild;", FOCUSED_CURSOR)?;
        template.after("let node=old.get(row.key);", "const fresh=!node;")?;
        template.patch(ROW_PLACEMENT, FOCUSED_PLACEMENT)?;
    }
    if census.fragment.is_some() && crate::tint::enabled(plan) {
        js.push_str(crate::bindings::MODE_SHEET);
        crate::bindings::skip_sheet(&mut template)?;
        template.before("node.remove();", "if(node!==modeSheet)")?;
    }
    let template = request_mount(&template, plan)?;
    let runtime = crate::bindings::data_resource_patch(plan, &template)?;
    let template = crate::head::simple_patch(plan, &runtime, census)?;
    let mut runtime =
        crate::mutation::guard_gates(plan, each_runtime(plan, &template, false)?, false)?;
    if extended {
        runtime = runtime
            .replace(
                "catch{kind='Shape'}",
                "catch(error){kind='Shape';reply.message=error.message}",
            )
            .replace(
                "reply.message||'',",
                "reply.message?resource.source+': '+reply.message:'',",
            );
    }
    if turned {
        runtime = crate::expr::dataset::guard_resource_turn(plan, &mut js, runtime, guarded)?;
    }
    js.push_str(&page.cold.activation());
    let runtime = runtime.replace(
        "node.onclick=row.press||null;",
        &(page.cold.bind_action(plan, false) + "node.onclick=row.press||null;"),
    );
    let runtime = crate::number_rows::wire(plan, runtime, false)?;
    let mut runtime = crate::active::events::wire(
        plan,
        plan.multiple_handlers(),
        &runtime,
        "node.onclick=row.press||null;",
        page.cold.sent(),
    )?;
    crate::projection::nodes::specialize(plan, page, &mut runtime)?;
    if plan
        .nodes
        .iter()
        .any(|n| !n.handlers.is_empty() && plan.repeated(n.arm))
    {
        js.push_str(&runtime.replace(
            "node.onclick=row.press||null;",
            "node._press=row.press;node._door=e=>r.contains(node)?(node._press(e),'Accepted'):'Dropped';node.onclick=row.press?node._door:null;",
        ));
    } else {
        js.push_str(&runtime);
    }
    if page.cold.actions() {
        js.push_str(choose(turned, "drain(verdict!=='Accepted');", "drain();"));
    }
    js.push_str("})();</script>");
    census.handler_count(plan, census.emitted_handlers)?;
    js.insert_str(
        maximum_start,
        &crate::list_maximum::runtime(plan, false, crate::list_maximum::Carrier::Resource),
    );
    page.activation = crate::expr::script(plan, js, false, false, census)?;
    Ok(())
}

#[cfg(test)]
#[path = "resource_tests.rs"]
mod resource_tests;
