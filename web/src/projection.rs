use crate::{
    control::submit,
    control_emission::optional,
    css_sheet::Hoist,
    diagnostic::{refusal, STATIC},
    events::Template,
    grouped, provenance,
};
use exact_core_engine::style_snapshot::SsrOccurrence::{Component, Fill, Row};
use exact_core_engine::{project_static_snapshot_at, DevStyleSnapshot, SsrInstanceStep, SsrNode};
use exact_diag::{Diagnostic, Range};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, NodesId, RegionKind::Each};
use exact_plan_analysis::viewport_reads::Reads;
use std::{collections::BTreeMap, path::Path};
#[cfg(test)]
#[path = "length_writer_tests.rs"]
mod length_writer_tests;
#[path = "nodes.rs"]
pub(crate) mod nodes;
#[cfg(test)]
#[path = "nodes_tests.rs"]
mod nodes_tests;
#[path = "painted_reads.rs"]
mod painted_reads;
#[path = "props.rs"]
pub(crate) mod props;
#[path = "styles.rs"]
pub(crate) mod styles;
#[cfg(test)]
#[path = "styles_tests.rs"]
mod styles_tests;
pub(crate) use crate::sanitize::escape;
use painted_reads::{mounted_live_style_choice, painted_viewport_reads};

// The input keeps its place in the parent layout unless its form is itself a split pane.
pub(crate) const SUBMIT_FORM_STYLE: &str = "display:contents";

#[derive(Default)]
pub(crate) struct Page {
    pub html: String,
    pub root_mode: String,
    pub host_head: String,
    pub app_head: String,
    pub activation: String,
    pub activation_view: Option<std::ops::Range<usize>>,
    /// The data split passes the document root to the route module.
    pub activation_module: bool,
    pub edit_activation: Option<String>,
    pub region_edits: Vec<crate::regions::Edit>,
    pub(crate) region_draft: Option<crate::regions::Draft>,
    /// Bytes of data and scripts between the rendered markup and the activation.
    pub tail: usize,
    pub request_head: crate::routes::requests::Launch,
    pub initial_read: bool,
    pub boot: crate::tx_lazy::Boot,
    pub row_helpers: String,
    pub shape_data: String,
    pub control_needs: crate::control::Needs,
    /// Present after projection has established which controls are mounted.
    pub(crate) cold_control: Option<()>,
    pub(crate) cold: crate::control::ColdControls,
    cold_unread: Vec<u32>,
    selected_options: std::collections::BTreeSet<u32>,
    pub(crate) inline_press: bool,
    pub(crate) rebind_controls: bool,
    pub control_hooks: Option<crate::control::Hooks>,
    pub(crate) view_helpers: crate::expr::Helpers,
    pub viewport_activation: bool,
    pub(crate) has_inline_script: bool,
    pub(crate) press_haptic: bool,
    pub(crate) window_baked: bool,
    /// At least one published component or list row still needs its instance key.
    pub(crate) stamp_keys: bool,
    pub viewport_reads: Option<Reads>,
    pub autofocus: bool,
    pub root_height: bool,
    pub(crate) ground: crate::ground::Ground,
    pub drag_style: String,
    pub covered: bool,
    pub split_style: String,
    pub grouped_style: String,
    pub part_style: String,
    pub tooltip: bool,
    dialog_popover: bool,
    popover_display: bool,
    pub animation_style: String,
    pub paired_paint: bool,
    pub destructive_ink: props::destructive::Ink,
    pub head: exact_plan_kernel_helpers::head::Head,
    pub hero_preloads: Vec<String>,
    pub elements: BTreeMap<String, Range>,
    /// What the media events of the document's own nodes need.
    pub(crate) media: crate::media::Early,
    pub region_links: Vec<String>,
    pub(crate) deferred_href: bool,
    /// The activation resolves an href through the routing table at run time.
    pub(crate) route_href: bool,
    pub region_sites: BTreeMap<NodesId, bool>,
    active: crate::active::Active,
}

impl Page {
    fn region_site(&mut self, site: NodesId) {
        self.region_sites
            .entry(site)
            .and_modify(|unique| *unique = false)
            .or_insert(true);
    }

    pub(crate) fn shift_activation_view(&mut self, prefix: usize) {
        self.boot.root += prefix;
        if let Some(view) = &mut self.activation_view {
            *view = view.start + prefix..view.end + prefix;
        }
        for edit in &mut self.region_edits {
            edit.shift(0, prefix);
        }
    }
}

fn record_region_link(links: &mut Vec<String>, href: &str) {
    if href.starts_with('/') && !href.starts_with("//") {
        links.push(href.split('#').next().unwrap().into());
    }
}

struct Context<'a> {
    runner: &'a DevStyleSnapshot,
    path: String,
    row_markup: Option<&'a crate::markup::row::Bake>,
    plan: &'a crate::plan::Plan<'a>,
    ranges: Option<(provenance::NodeRanges<'a>, &'a Path)>,
    routes: &'a [(String, String)],
    census: &'a mut crate::census::Census,
    live: bool,
    resource_keys: bool,
    split: bool,
    split_root: Option<String>,
    outlet: ColdOutlet<'a>,
    ids: props::MountedIds,
}

#[derive(Clone, Copy)]
enum ColdOutlet<'a> {
    Absent,
    Known(&'a str),
    Request(Option<exact_plan::NodesId>),
}

impl ColdOutlet<'_> {
    fn covers(
        self,
        plan: &crate::plan::Plan,
        site: NodesId,
        value: Option<&str>,
        shared: bool,
    ) -> bool {
        match self {
            Self::Absent => false,
            Self::Known(key) => value != Some(key) || shared && !pattern_key_is_stable(plan, site),
            Self::Request(outlet) => {
                let same_key = |root| {
                    let key = |node: NodesId| {
                        props::binding(plan, node.0 as usize, PropId::NavigationKey)
                    };
                    let (a, b) = (key(root)?, key(site)?);
                    let same_scope = plan.node(root).arm == plan.node(site).arm;
                    Some(same_scope && plan.code(a.expr) == plan.code(b.expr))
                };
                !outlet.and_then(same_key).unwrap_or(false)
            }
        }
    }
}

pub(crate) fn frame_region<'a>(
    plan: &'a crate::plan::Plan,
    arm: Option<ArmsId>,
    depth: u64,
) -> Option<&'a exact_plan::RegionsRow> {
    let (_, id) = plan.arm_path(arm).nth(depth as usize)?;
    Some(plan.region(id))
}

#[derive(Clone, Copy)]
enum RouteRow {
    Tab,
    Visit,
}

// Only the router's own tab and visit rows have a stable identity on a shared document.
fn cold_route_row(plan: &crate::plan::Plan, arm: Option<ArmsId>, depth: u64) -> Option<RouteRow> {
    use exact_plan::{Opcode, RegionKind, Stdlib};
    let region = frame_region(plan, arm, depth)?;
    if region.kind != RegionKind::Each {
        return None;
    }
    let [load, read] = crate::plan::pair(plan, region.subject)?;
    let router = load.op == Opcode::LoadSlot
        && plan
            .router
            .is_some_and(|slot| u64::from(slot.0) == load.args[0]);
    match (router, load.op, read.op, read.args[0]) {
        (true, _, Opcode::Call, call) if call == Stdlib::Stack as u64 => Some(RouteRow::Visit),
        (true, _, Opcode::Field, 1) => Some(RouteRow::Tab),
        (_, Opcode::LoadItem, Opcode::Field, 1)
            if matches!(
                cold_route_row(plan, region.arm, load.args[0]),
                Some(RouteRow::Tab)
            ) =>
        {
            Some(RouteRow::Visit)
        }
        _ => None,
    }
}

fn pattern_key_is_stable(plan: &crate::plan::Plan, site: NodesId) -> bool {
    use exact_plan::{Opcode as O, Stdlib as F};
    let Some(key) = props::binding(plan, site.0 as usize, PropId::NavigationKey) else {
        return true;
    };
    let code = crate::active::walk(plan, vec![key.expr]);
    let arm = plan.node(site).arm;
    code.iter().enumerate().all(|(i, op)| {
        let next = code.get(i + 1);
        let field = next.filter(|op| op.op == O::Field).map(|op| op.args[0]);
        match op.op {
            O::Call
                if matches!(
                    F::from_wire(op.args[0] as u8),
                    Some(F::SearchParam | F::Fragment)
                ) =>
            {
                false
            }
            O::Call if op.args[0] == F::Top as u64 => matches!(field, Some(0 | 1 | 3)),
            O::LoadSlot => {
                plan.router
                    .is_some_and(|slot| u64::from(slot.0) == op.args[0])
                    && (field == Some(0)
                        || next.is_some_and(|op| op.op == O::Call && op.args[0] == F::Top as u64))
            }
            O::LoadItem => match cold_route_row(plan, arm, op.args[0]) {
                Some(RouteRow::Tab) => field == Some(0),
                Some(RouteRow::Visit) => matches!(field, Some(0 | 1 | 3)),
                None => false,
            },
            O::LoadBound | O::LoadIndex | O::LoadLocal | O::LoadParam | O::LoadResource => false,
            _ => true,
        }
    })
}

#[cfg(test)]
pub(crate) fn project(
    runner: &DevStyleSnapshot,
    map: &contract::SourceMap,
    app: &Path,
    routes: &[(String, String)],
    census: &mut crate::census::Census,
    live: bool,
    turn_candidate: bool,
) -> Result<Page, Box<Diagnostic>> {
    project_plan(
        crate::plan::Plan::new(runner.plan()),
        runner,
        Some((map, app)),
        routes,
        census,
        (live, turn_candidate),
    )
}

pub(crate) fn project_plan<'p>(
    mut plan: crate::plan::Plan<'p>,
    runner: &'p DevStyleSnapshot,
    sources: Option<(&'p contract::SourceMap, &Path)>,
    routes: &[(String, String)],
    census: &mut crate::census::Census,
    (live, turn_candidate): (bool, bool),
) -> Result<Page, Box<Diagnostic>> {
    let _theme_tables = exact_plan_kernel_helpers::bridge::hold_theme_tables(runner.plan());
    plan.idref_sources = sources.map(|(map, _)| map);
    // The handler census compares this document's records with what it emits.
    census.document_handlers.clear();
    #[cfg(test)]
    census.observe_routes(&mut plan);
    plan.facts.development = census.development;
    plan.facts.test_hooks = census.test_hooks;
    plan.facts.drawings = census.drawings.clone();
    plan.facts.worlds = census.worlds.clone();
    plan.facts.mounted_refs = census.mounted_refs;
    plan.facts.tooltips = census.tooltips;
    plan.facts.shortcuts.clone_from(&census.shortcuts);
    plan.facts.modules = census.modules.clone();
    plan.facts.motion = census.motion.clone();
    plan.facts.media = census.media.clone();
    plan.facts
        .authored_tab_keys
        .clone_from(&census.authored_tab_keys);
    plan.facts.viewport_bake = plan
        .resources
        .iter()
        .filter(|row| crate::resource::sources::platform(&plan, row))
        .filter_map(|row| {
            runner.resource(plan.str(row.name)).map(|value| {
                (
                    row.name.0,
                    (
                        value.clone(),
                        !runner.resource_is_placeholder(plan.str(row.name)),
                    ),
                )
            })
        })
        .collect();
    let mut active = crate::active::Active::default();
    if turn_candidate {
        plan.facts.mounted_turn = runner
            .roots()
            .iter()
            .any(|root| mounted_live_style_choice(runner.view_node(*root).unwrap(), runner, &plan));
        plan.facts.live_length = crate::bindings::reachable_length(&plan);
        if !live && !plan.facts.local_turn() && crate::head::owns(&plan, census) {
            census.mixed |= routes.len() > 1;
            match crate::head::action_script(&plan, runner) {
                Some(script) => active = script,
                None => plan.facts.mounted_turn = true,
            }
        }
    }
    census.local_turn |= plan.facts.local_turn();
    let live = live || plan.facts.local_turn();
    if live {
        crate::commands::prove_row_ids(&plan);
    }
    let plan = &plan;
    if census.development && census.selections.is_none() {
        let (map, app) = sources.ok_or_else(|| unsupported("Development needs source ranges"))?;
        let (sites, selections) =
            provenance::sites(plan, map, app, census.session_selection).map_err(unsupported)?;
        census.sites = sites;
        census.selections = Some(selections);
        if census.fragment.is_none() && census.embed.is_none() {
            census.inspector_documents = routes.len();
        }
    }
    let mut page = Page {
        cold_control: Some(()),
        head: runner.head(),
        active,
        root_mode: crate::window_mode::initial(plan, runner),
        host_head: crate::commands::scheme_head(census.scheme_cookie.as_ref()),
        ..Page::default()
    };
    page.cold.routed = plan.router.is_some();
    census.layout_defaults = styles::LayoutDefaults::default();
    census.editable_button_layout = false;
    census.root_height = false;
    census.local_insets = 0;
    census.paired_paint = false;
    census.unreachable_destructive.clear();
    census.mounted_shadows.clear();
    if crate::resource::sources::platforms(plan) {
        page.viewport_reads = Some(painted_viewport_reads(plan, runner));
    }
    let literal_mode = if !live && census.fragment.is_none() {
        crate::window_mode::bare(plan)
    } else {
        None
    };
    census.literal_window = literal_mode;
    let covers = live
        && census.fragment.is_none()
        && !census.defer_cover
        && plan.router.is_some()
        && crate::routes::joined(plan);
    let split = crate::routes::split::active(plan, census);
    if split {
        page.covered = true;
    }
    let row_markup = census.row_markup.clone();
    let mut context = Context {
        resource_keys: live && crate::resource::adopts_by_key(plan, census.development),
        runner,
        path: String::new(),
        row_markup: row_markup.as_deref(),
        plan,
        ranges: sources.map(|(map, app)| (provenance::NodeRanges::new(map), app)),
        routes,
        census,
        live,
        split,
        split_root: split
            .then(|| crate::routes::split::cold_root(plan, runner))
            .flatten(),
        outlet: ColdOutlet::Absent,
        ids: props::MountedIds::default(),
    };
    for (index, root) in runner.roots().iter().enumerate() {
        let node = runner.view_node(*root).expect("A snapshot root exists");
        let key = node.props.str(PropId::NavigationKey);
        context.outlet = match key
            .filter(|_| (covers || split) && node.props.str(PropId::NavigationBack).is_some())
        {
            Some(key) if context.census.pattern_cover => {
                let site = runner.view_site(node.id);
                if site.is_some_and(|site| pattern_key_is_stable(plan, site)) {
                    ColdOutlet::Known(key)
                } else {
                    ColdOutlet::Request(site)
                }
            }
            Some(key) => ColdOutlet::Known(key),
            None => ColdOutlet::Absent,
        };
        let collect_links = context.census.split_regions;
        emit(node, index, &mut page, &mut context, collect_links, true);
    }
    if crate::control::admission::outside(plan) {
        page.cold.leave();
    } else {
        let fragment = context.census.fragment.is_some();
        let facts = crate::control::Hooks::for_plan(plan, plan, false, fragment);
        page.cold.cut(plan, &facts);
    }
    page.cold.hear(plan, &mut page.media, context.census);
    context.census.media.recorded = page.cold.early.recorded;
    // A page with web sign-in is refused live or baked, so no page settled at build publishes
    // an account value without the account runtime.
    let auth = crate::admission::auth::refusal(plan, context.census, live);
    if let Some(why) = auth {
        context.census.refuse("plan:script", why);
    }
    if live {
        context.census.unreachable_destructive =
            props::destructive::live(plan, runner, &mut page.destructive_ink);
        if context.census.route_launch && !plan.resources.is_empty() {
            let set = exact_plan::launch_set::LaunchSet::derive(plan);
            let keep_headers = !crate::web_keep::eligible_indices(plan, context.census).is_empty();
            page.request_head = crate::routes::requests::document(plan, runner, &set, keep_headers)
                .map_err(unsupported)?;
            page.initial_read = crate::routes::requests::initial_read(plan, runner, &set);
        }
        if !context.census.emitted_live || context.census.refusals.is_empty() {
            context.census.emitted_live = true;
            if auth.is_none() {
                let result =
                    crate::activation_cache::ActivationCache::run(plan, &mut page, context.census);
                context.census.take("plan:script", result, ());
            }
        }
        page.root_height |= context.census.root_height;
        page.paired_paint |= context.census.paired_paint;
        if context.census.refusals.is_empty() && !page.activation.is_empty() {
            // Bind fixed route reads after the shared cache so each document gets its own visits.
            if plan.router.is_some()
                && !crate::routes::activated(plan, context.census.development)
                && plan.facts.cold_region.is_none()
            {
                let entry = crate::regions::fixed_reads(plan, runner).map_err(unsupported)?;
                page.activation
                    .insert_str(crate::expr::SCRIPT_START.len(), &entry);
                page.shift_activation_view(entry.len());
            }
            crate::control::activate(plan, &mut page).map_err(unsupported)?;
            crate::markup::row::finish(context.census, &mut page);
        }
    } else if literal_mode.is_none() {
        page.activation = page
            .active
            .script(plan, page.cold, context.census)
            .map_err(unsupported)?;
    }
    let before = page.html.len();
    let active = !page.activation.is_empty() || page.inline_press;
    if active && live {
        submit::document(plan, &mut page, context.census, runner);
    }
    crate::control::cold_doors(
        &mut page.html,
        page.cold,
        &page.media,
        &page.cold_unread,
        active,
        page.activation_module,
        crate::control::retain_focus(plan),
        context.census.fragment.as_deref(),
    );
    // The cold doors write only scripts.
    page.has_inline_script |= page.html.len() > before;
    let tail = page.html.len();
    let slider = |rule: &String| rule.starts_with("input[data-exact-slider-fill=");
    if plan.facts.part_rules.borrow().iter().any(slider) {
        page.html.push_str("<script>");
        page.html.push_str(include_str!("slider.js"));
        page.html.push_str("</script>");
        page.has_inline_script = true;
    }
    // Route templates reuse the opening document's styles and tooltip handler.
    if live {
        let shared = plan.facts.tx_split || context.census.shared_region_url;
        for (site, node) in plan.view_nodes() {
            if props::has_prop(plan, site, PropId::Popover)
                && (shared || crate::regions::emitted_node(plan, &node))
            {
                page.note_popover(plan, site);
            }
        }
    }
    crate::tooltip::publish(plan, &mut page);
    page.press_haptic = plan.facts.emitted_press_haptic.get();
    if page.press_haptic && context.census.embed.is_none() {
        crate::press_haptic::publish(&mut page);
    }
    if let Some(policy) = &plan.facts.shortcuts {
        crate::shortcuts::publish(policy, &mut page, crate::events::modal_keys(plan));
    }
    page.close_root();
    crate::routes::requests::join_constant_launch(&mut page, context.census);
    page.tail = page.html.len() - tail;
    if !context.census.defer_activation() {
        page.html.push_str(&page.activation);
    }
    if let Some((map, app)) = sources {
        page.control_needs = crate::control::needs(plan, map, app);
    }
    page.animation_style = crate::keyframes::stylesheet(plan);
    page.part_style = plan.facts.part_rules.borrow().iter().cloned().collect();
    page.part_style
        .extend(plan.facts.materials.borrow().iter().cloned());
    if page.popover_display {
        page.part_style.push_str("[popover]:not(");
        page.part_style
            .push_if(page.dialog_popover, "dialog[open],");
        page.part_style
            .push_str(":popover-open){display:none!important}");
    }
    context.census.local_insets |= plan.facts.local_insets.get();
    if split {
        page.split_style = crate::routes::split::style_for(plan, context.census.embed.is_some());
    }
    if context.census.refusals.is_empty() {
        context.ids.check(runner, context.census);
    }
    Ok(page)
}

fn emit(
    node: SsrNode<'_>,
    index: usize,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
) {
    let start = context.path.len();
    if context.census.development {
        use std::fmt::Write;
        if start != 0 {
            context.path.push('/');
        }
        write!(context.path, "{index}").unwrap();
    }
    if let Err(d) = emit_checked(node, page, context, collect_links, interactive) {
        let runner = context.runner;
        if let Some(site) = runner.view_site(node.id) {
            let site = site.0;
            let message = d
                .message
                .strip_prefix(&format!("Node {site} needs "))
                .unwrap_or(&d.message);
            context.census.refuse(format!("node:{site}"), message);
        } else {
            let parent = |node: &SsrNode<'_>| node.parent.and_then(|id| runner.view_node(id));
            let site = std::iter::successors(parent(&node), parent)
                .find_map(|ancestor| runner.view_site(ancestor.id));
            context.census.refuse_unmapped_node(site, *d);
        }
        for (index, child) in node.child_nodes().enumerate() {
            emit(child, index, page, context, collect_links, interactive);
        }
    }
    context.path.truncate(start);
}

// Keep attribute and style projection off the stack while visiting descendants.
struct OpenElement {
    close: String,
    collect_links: bool,
    interactive: bool,
    label: bool,
    saved_preloads: Option<usize>,
    literal_press: Option<String>,
    enabled: bool,
    window: Option<crate::list_window::Window>,
}

fn property_owner(runner: &DevStyleSnapshot, site: NodesId, id: PropId) -> String {
    let binding = runner.plan().node(site).bindings.iter().find(|b| {
        let b = runner.plan().binding(*b);
        b.kind == exact_plan::BindingKind::Prop && b.id == id as u16
    });
    binding.map_or_else(
        || format!("node:{}", site.0),
        |b| format!("binding:{}", b.0),
    )
}

fn open(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    mut collect_links: bool,
    mut interactive: bool,
) -> Result<Option<OpenElement>, Box<Diagnostic>> {
    let runner = context.runner;
    let Context {
        runner: _,
        resource_keys,
        path,
        row_markup,
        plan,
        ranges,
        routes,
        census,
        live,
        split,
        split_root,
        outlet,
        ids,
    } = context;
    let site = runner.view_site(node.id).ok_or_else(|| {
        if node.props.str(PropId::ListItemKey).is_some() {
            refusal(
                STATIC,
                "A windowed list row needs its live web projection",
                "Remove virtualized=true to render this as an ordinary list",
            )
        } else {
            unsupported("A node lacks its plan site")
        }
    })?;
    if node.is_root {
        page.open_root(plan, site, &node, *live, runner, census)?;
    }
    if !*live
        && !*split
        && node.props.str(PropId::NavigationKey).is_some()
        && runner.inactive(node.id)
    {
        return Ok(None);
    }
    let authored = plan.node(site);
    if !*live && node.props.contains(PropId::Popover) {
        page.note_popover(plan, site.0 as usize);
    }
    if census.native {
        for key in authored
            .bindings
            .iter()
            .map(|b| format!("binding {}", b.0))
            .chain(authored.handlers.iter().map(|h| format!("handler {}", h.0)))
        {
            if !census.drops(&key) {
                census.record(key, "markup");
            }
        }
    }
    let occurrences = || runner.view_occurrences(node.id);
    // Form IDs are document-wide even where patch keys only distinguish siblings.
    let qualified = || {
        // Match the qualified paths from component factories and keyed loops.
        let path = crate::resource::comma(
            occurrences().filter_map(|step| crate::component_factories::qualified_step(plan, step)),
        );
        optional(!path.is_empty(), || format!("[{path}]"))
    };
    let suffix = if plan.facts.variable_address {
        escape(&qualified())
    } else if *resource_keys {
        escape(&crate::resource::row_suffix(
            plan,
            String::new(),
            occurrences(),
        ))
    } else {
        // The documents of a development app with routes and keyed content all remove the script
        // before they count rows, so the scripts stay equal and can share one file.
        let alike = plan.facts.development && plan.router.is_some();
        let any = || !plan.component_uses.is_empty() || plan.regions.iter().any(|r| r.kind == Each);
        page.stamp_keys |= *live && (alike && any() || occurrences().next().is_some());
        String::new()
    };
    let live_key = |prefix: char| {
        live.then(|| format!(" data-k=\"{prefix}{}{suffix}\"", site.0))
            .unwrap_or_default()
    };
    // The outlet adopts visits as direct children. A window rail would be
    // adopted as the first visit and leave its old row inside the new one.
    let cold_mount = *live
        && node.node_type == NodeType::List
        && node.props.bool(PropId::Virtualized) == Some(true)
        && !crate::list_window::visit_list(plan, site);
    let window = cold_mount
        .then(|| crate::list_window::pitch(plan, site))
        .flatten();
    if cold_mount
        && window.is_none()
        && !(*split && crate::routes::split::pane(plan, site.0 as usize))
    {
        if census.split_regions {
            page.region_site(site);
        }
        page.html.push_str(&format!("<div{}></div>", live_key('n')));
        return Ok(None);
    }
    let range = ranges
        .as_mut()
        .map(|(ranges, app)| ranges.range(site.0 as usize, app))
        .transpose()
        .map_err(unsupported)?;
    let at = |mut d: Diagnostic| {
        d.range.clone_from(&range);
        d
    };
    let needs = |e| at(unsupported(format!("Node {} needs {e}", site.0)));
    if node.node_type == NodeType::Head {
        for (id, value) in node.props.iter() {
            crate::head::validate(id, value.as_str()).map_err(|why| at(unsupported(why)))?;
        }
        if !*live {
            for id in authored.bindings.iter() {
                if !page.active.bound(site, plan.binding(id).id) {
                    census.record(format!("binding {}", id.0), "markup");
                }
            }
        }
        return Ok(None);
    }
    let drawing = plan.facts.drawings.admits(plan, &authored);
    let world = plan.facts.worlds.admits(plan, &authored);
    let native_view = plan.facts.modules.view_tag(plan, &authored);
    let kind = if drawing || world || native_view.is_some() {
        NodeType::View
    } else {
        node.node_type
    };
    let (tag, namespace) = if crate::preview::managed(plan, &authored) {
        ("exact-preview", nodes::HTML)
    } else if let Some(custom_tag) = native_view {
        (custom_tag, nodes::HTML)
    } else {
        nodes::element(kind, node.props).map_err(needs)?
    };
    let tag = match node.is_inline_run() {
        true => nodes::inline_run(tag, node.props.str(PropId::Href).is_some()),
        false => tag,
    };
    let row = row_markup
        .map(|bake| {
            bake.content(
                site.0 as usize,
                node.props.str(PropId::Text).unwrap_or_default(),
            )
        })
        .transpose()
        .map_err(unsupported)?
        .flatten();
    let constant = if row.is_none() {
        crate::static_pages::project_node_markup(
            plan,
            site.0 as usize,
            node.props.str(PropId::Text).unwrap_or_default(),
            *live,
            *row_markup,
        )?
    } else {
        None
    };
    let heading = heading_tag(node.props).map_err(|e| at(unsupported(e)))?;
    let tag = heading.as_deref().unwrap_or(tag);
    if tag == "button" && node.props.bool(PropId::Destructive) == Some(true) {
        page.destructive_ink.include(plan, site.0 as usize);
    }
    let pressable = node.node_type == NodeType::Pressable && tag == "button";
    interactive &= node.props.bool(PropId::Inert) != Some(true);
    let enabled = interactive && node.props.bool(PropId::Disabled) != Some(true);
    let kind = crate::control::row_kind(plan, site.0 as usize, &authored);
    let handles = |event| plan.events(&authored).any(|kind| kind == event);
    page.media.hear(plan, &authored, node.props, census);
    let reader = handles(exact_plan::EventKind::Input) || handles(exact_plan::EventKind::Change);
    let text_reader = kind == 2 && matches!(tag, "input" | "textarea") && reader;
    if plan.router.is_some()
        && enabled
        && kind == 1
        && !reader
        && nodes::bound_value(plan, &authored)
    {
        page.cold.unread = true;
        page.cold_unread.push(site.0);
    }
    page.cold.choice_reader |= enabled && kind == 1 && reader;
    page.cold.select_reader |= enabled && kind == 1 && reader && tag == "select";
    page.cold.checked_reader |= enabled
        && kind == 1
        && reader
        && node
            .props
            .str(PropId::Type)
            .is_some_and(|kind| matches!(kind, "checkbox" | "switch"));
    page.cold.calendar_reader |= enabled
        && kind == 1
        && reader
        && matches!(
            node.props.str(PropId::Type),
            Some("date" | "time" | "datetime-local")
        );
    page.cold.range_reader |=
        enabled && kind == 1 && reader && node.props.str(PropId::Type) == Some("range");
    page.cold.mounted_reader |= text_reader;
    page.cold.reader |= enabled && text_reader;
    let control_press = plan.router.is_some() && kind == 1;
    let records_press =
        enabled && (tag == "button" || control_press) && handles(exact_plan::EventKind::Press);
    page.cold.press |= records_press;
    page.cold.control_press |= records_press && control_press;
    let reset = optional(pressable, || props::pressable_reset(plan, site.0 as usize));
    let default_css = nodes::default_css(node.node_type, node.style.mask.has(StyleId::OverflowY));
    let img_auto = crate::img_dims::auto_css(plan, site.0 as usize, tag);
    let prefix = format!("{reset}{default_css}{img_auto}");
    let (excluded, hoist) = if census.development {
        (std::collections::BTreeSet::new(), Hoist::None)
    } else {
        crate::css_sheet::class_split(plan, site.0 as usize, tag, &census.pointer)
    };
    // A static route has no activation that could remount a row in a different document.
    let share = (census.native && census.css_sheet.enabled)
        || crate::css_sheet::can_share_class(plan, site, census);
    let split_prefix = share && hoist == Hoist::Prefix;
    let label = live
        .then(|| crate::resource::range_rows::plain_label(plan, site, tag))
        .flatten();
    let (body_css, dyn_css) = styles(
        &node,
        label.is_some_and(|l| l.native_display),
        site.0,
        plan,
        census,
        census.literal_window.map(|_| runner),
        if split_prefix { Some(&excluded) } else { None },
    );
    let (css, prefix_split) = if census.development {
        (format!("{prefix}{body_css}"), None)
    } else if split_prefix {
        let static_css = crate::css_sheet::normalize_css(&prefix, &body_css, &excluded);
        if !static_css.is_empty() {
            (String::new(), Some((static_css, dyn_css)))
        } else {
            (dyn_css, None)
        }
    } else {
        (
            crate::css_sheet::normalize_css(&prefix, &body_css, &excluded),
            None,
        )
    };
    page.autofocus |= node.props.bool(PropId::Autofocus) == Some(true);
    page.paired_paint |= node
        .style
        .mask
        .iter()
        .any(|id| styles::paired_value(node.style.get(id)));
    if *live && !page.paired_paint {
        census.mounted_shadows.insert(site.0 as usize);
    }
    if *live && matches!(node.node_type, NodeType::Control | NodeType::TextInput) && kind != 0 {
        page.cold.mounted = true;
        page.cold.discrete |= kind == 1;
    }
    let mut row_id = String::new();
    if *live && census.split_regions {
        page.region_site(site);
    }
    let mut attrs = live_key('n') + if pressable { " type=\"button\"" } else { "" };
    let part = grouped::part(plan, site.0 as usize);
    let part = part.html(plan, runner, node, site.0 as usize, &mut attrs);
    if styles::svg_region(node.node_type) {
        for id in node
            .style
            .mask
            .iter()
            .filter(|&id| styles::region_length(id))
        {
            let value = styles::region_value(tag, node.style, id, plan).map_err(needs)?;
            attrs.push_str(&format!(" {}=\"{}\"", styles::css_name(id), escape(&value)));
        }
    }
    if *live && crate::mode::has_pin(plan, site) && crate::mode::folded(plan, site).is_none() {
        let tuple = crate::mode::words(plan, runner.view_tuple_at(node.id)).join(" ");
        attrs.push_str(&format!(" data-exact-mode=\"{}\"", escape(&tuple)));
    }
    nodes::input_attributes(plan, site, tag, |name, value| {
        attrs.push_str(&format!(r#" {name}="{value}""#));
    });
    if census.control_paint.contains_key(&(site.0 as usize)) {
        attrs.push_str(&format!(" data-exact-control=\"{}\"", site.0));
    }
    if let Some(name) = census.pointer.marker(site.0) {
        attrs.push_str(&format!(" {name}=\"{}\"", site.0));
    }
    attrs.push_if(
        plan.facts.authored_tab_keys.contains(&site.0),
        " data-exact-key=\"\"",
    );
    let mask = node.style.mask.union(node.style.written);
    if let Some(m) = census
        .layout_defaults
        .mark(tag, heading.is_some(), pressable, mask)
    {
        attrs.push_str(&format!(" data-exact-layout=\"{m}\""));
    }
    if records_press && control_press && !crate::control::admission::outside(plan) {
        crate::control::admission::writer();
        attrs.push_str(" data-control-press");
    }
    if let Some(slot) = crate::control::gesture_values::slots(plan).get(&(site.0 as usize)) {
        page.cold.gesture_values = true;
        attrs.push_str(&format!(" data-gesture-slot=\"{slot}\""));
    }
    if *live && text_reader && crate::web_persist::persisted_field(plan, census, site.0 as usize) {
        page.cold.persisted_text = true;
        attrs.push_str(" data-exact-persist");
    }
    attrs.push_if(
        crate::control::readonly(plan, site.0 as usize, &authored),
        " readonly",
    );
    let stepped_range = props::stepped_range(plan, site.0 as usize);
    if stepped_range {
        attrs.push_str(&format!(
            " min=\"{}\"",
            exact_kernel_style::Range::of(node.props).min
        ));
    }
    if *split && namespace == nodes::HTML && crate::resource::navigation_shell(plan, site) {
        let top = crate::routes::split::cold_shell_top(plan, runner, &node, |site, key| {
            outlet.covers(plan, site, key, census.pattern_cover)
        });
        attrs.push_str(&format!(r#" data-route-top="{top}""#));
        if !top {
            collect_links = false;
            if node.props.bool(PropId::Inert) != Some(true) {
                interactive = false;
                attrs.push_str(" inert");
            }
        }
    }
    let implicit_role = match (node.node_type, tag) {
        (NodeType::TextInput, _) => Some("textbox"),
        (NodeType::Pressable, _) => Some(if pressable { "button" } else { "link" }),
        (NodeType::Control, "progress") => Some("progressbar"),
        (NodeType::Control, "select") => Some(nodes::SELECT_ROLE),
        (NodeType::Control, _) => Some("button"),
        _ => None,
    };
    let inline_symbol = node.node_type == NodeType::Image && tag == "svg";
    let decorative =
        inline_symbol && props::artwork::symbol_control(plan, site).initial(runner, node);
    if node.node_type == NodeType::Image {
        census.record_image(site.0 as usize, decorative);
    }
    let mut symbol = None;
    let mut region_link = None;
    let mut img_src_at = None;
    let form = crate::active::events::form(plan, &authored);
    let mut form_attrs = (form && *split && !plan.route_splits.is_empty()).then(String::new);
    let shared = split
        .then(|| crate::routes::split::cold_component_key(plan, runner, &node, site))
        .flatten();
    let implied = shared.as_ref().map(|key| (PropId::NavigationKey, key));
    for (id, value) in node.props.iter().chain(implied) {
        let key = format!("property {}:{}", site.0, id.name());
        census.want(key.clone());
        if census.drops(&key) {
            continue;
        }
        let mut attribute = || {
            props::attribute_at(plan, runner, node, id, value, (tag, namespace), ids).map_err(needs)
        };
        let result = (|| -> Result<(), Box<Diagnostic>> {
            match id {
                PropId::ImageSource if inline_symbol => {
                    let art =
                        props::symbol(plan, value.as_str().unwrap_or_default()).map_err(needs)?;
                    attrs.push_str(&art.attributes(plan, site.0 as usize, decorative, node));
                    symbol = Some(art);
                }
                PropId::Min if stepped_range => {}
                PropId::NativeViewModuleName | PropId::NativeViewProps if native_view.is_some() => {
                }
                PropId::ListRows if cold_mount => {}
                PropId::AccessibilityRole
                    if part.role.is_some()
                        || part.wrapper.is_some() && value.as_str() == Some("listitem") => {}
                PropId::AccessibilityRole
                    if implicit_role.is_some() && value.as_str() == implicit_role => {}
                PropId::Text
                    if matches!(
                        node.node_type,
                        NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
                    ) => {}
                PropId::NavigationKey if namespace == nodes::HTML => {
                    use crate::routes::split;
                    let key = value.as_str();
                    let covered = outlet.covers(plan, site, key, census.pattern_cover);
                    let list = (split_root.as_deref() == key)
                        .then(|| split::width(plan, site.0 as usize))
                        .flatten();
                    let pane = *split && (shared.is_some() || split::pane(plan, site.0 as usize));
                    let attrs = form_attrs.as_mut().unwrap_or(&mut attrs);
                    let shown = pane
                        && split::append_cold_split_attrs(
                            plan,
                            runner,
                            key,
                            census.embed.is_some(),
                            covered,
                            list,
                            attrs,
                        );
                    split::append_cold_modal_attrs(plan, runner, site.0 as usize, &node, attrs);
                    if covered {
                        page.covered = true;
                        collect_links = false;
                        if !shown || split::cold_modal(plan, &node, runner) {
                            attrs.push_if(!*split, " data-route-pane");
                            if node.props.bool(PropId::Inert) != Some(true) {
                                interactive = false;
                                attrs.push_str(" inert");
                            }
                        }
                    } else if !*split
                        && crate::routes::joined(plan)
                        && crate::output::plan_has_tabpanel(plan)
                    {
                        attrs.push_str(" data-route-pane=\"0\"");
                    }
                }
                PropId::NavigationKey => {}
                PropId::NavigationSplit
                    if *split
                        && crate::routes::split::width(plan, site.0 as usize).is_some()
                        && !crate::routes::split::stack_root(&node, runner) =>
                {
                    return Err(at(unsupported(
                        "navigationSplit belongs on the stack's root visit pane",
                    ))
                    .into());
                }
                PropId::NavigationSplit
                    if *split && crate::routes::split::is_placeholder(plan, site.0 as usize) =>
                {
                    attrs.push_str(" data-route-split-empty=\"\"");
                }
                id if *split && crate::routes::split::owns_property(plan, site.0 as usize, id) => {}
                id if crate::routes::split::browser_default(id, || value.as_str()) => {}
                PropId::Fe => {}
                PropId::SemanticTag => {
                    if value.as_str() == Some("remote-surface") {
                        attrs.push_str(" data-exact-surface=\"remote\"");
                    } else if value.as_str() == Some("widget-surface") {
                        attrs.push_str(" data-exact-surface=\"widget\"");
                    }
                }
                PropId::NavigationBack if value.as_str() == Some("") => {}
                PropId::Href if namespace == nodes::HTML => {
                    if tag != "a" {
                        return Err(
                            at(unsupported("A link handler needs anchor projection")).into()
                        );
                    }
                    let raw = value.as_str().unwrap_or("");
                    let unreachable =
                        |why| at(unsupported(format!("Unreachable link {raw}: {why}")));
                    props::href_url(raw).map_err(unreachable)?;
                    let href = crate::routes::href(plan, raw).map_err(unreachable)?;
                    let target = href.split('#').next().unwrap();
                    let sibling = crate::routes::external(plan, raw);
                    if !sibling
                        && href.starts_with('/')
                        && !href.starts_with("//")
                        && (!runner.route_matches(target)
                            || (!*live
                                && !census.native
                                && !routes.iter().any(|(url, _)| url == target)))
                    {
                        return Err(at(unsupported(format!("Unreachable link {href}"))).into());
                    }
                    if census.defer_route_links && census.deferred_route_hrefs.contains(&site) {
                        page.deferred_href = true;
                    } else {
                        attrs.push_str(&format!(" href=\"{}\"", escape(&href)));
                    }
                    // Formatting a local link can make it look like a sibling.
                    attrs.push_if(
                        !sibling && crate::routes::external(plan, &href),
                        " data-exact-local=\"1\"",
                    );
                    if collect_links && !sibling {
                        region_link = Some(href);
                    }
                }
                PropId::Target if tag == "a" && namespace == nodes::HTML => {
                    let raw = value.as_str().unwrap_or("");
                    let win_mode = props::exact_link_window(raw);
                    let needs_noopener = win_mode.is_some() || raw.eq_ignore_ascii_case("_blank");
                    if let Some(mode) = win_mode {
                        attrs.push_str(&format!(" target=\"_blank\" data-route-window=\"{mode}\""));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                    attrs.push_if(
                        needs_noopener && node.props.str(PropId::Rel).is_none(),
                        " rel=\"noopener\"",
                    );
                }
                PropId::Rel if tag == "a" && namespace == nodes::HTML => {
                    let needs_noopener = node.props.str(PropId::Target).is_some_and(|t| {
                        t.eq_ignore_ascii_case("_blank") || props::exact_link_window(t).is_some()
                    });
                    if needs_noopener {
                        let merged = props::merge_noopener(value.as_str());
                        attrs.push_str(&format!(" rel=\"{}\"", escape(&merged)));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                }
                PropId::Type
                    if node.node_type == NodeType::Control
                        && matches!(tag, "progress" | "select") => {}
                PropId::Type if node.node_type == NodeType::Control && tag == "button" => {
                    attrs.push_str(" type=\"button\"")
                }
                PropId::AccessibilityRole | PropId::AccessibilityHeadingLevel
                    if heading.is_some() => {}
                PropId::FontShorthand if heading.is_some() => {}
                _ => {
                    let attr = attribute()?;
                    if id == PropId::Inert && !attr.is_empty() {
                        collect_links = false;
                    }
                    if tag == "img" && id == PropId::ImageSource {
                        img_src_at = Some(attrs.len());
                        if let Some(path) =
                            crate::assets::image_paths::unmapped(plan, value.as_str())
                        {
                            census.unmapped_images.insert((path, site.0 as usize));
                        }
                    }
                    if id == PropId::TestId && label.is_some_and(|l| l.fixed) {
                        row_id = attr;
                    } else if tag == "img" && id == PropId::Loading {
                        if let Some(pos) = img_src_at {
                            attrs.insert_str(pos, &attr);
                            img_src_at = Some(pos + attr.len());
                        } else {
                            attrs.push_str(&attr);
                        }
                    } else {
                        attrs.push_str(&attr);
                    }
                }
            }
            Ok(())
        })();
        if let Err(d) = result {
            let owner = property_owner(runner, site, id);
            let prefix = format!("Node {} needs ", site.0);
            census.refuse(owner, d.message.strip_prefix(&prefix).unwrap_or(&d.message));
        }
        // Document identity and native anchor roles are supplied by the HTML element.
        for binding in authored.bindings.iter() {
            let b = plan.binding(binding);
            if b.kind == exact_plan::BindingKind::Prop
                && b.id == id as u16
                && !*live
                && !crate::active::reads_state(plan, b.expr)
            {
                census.record(format!("binding {}", binding.0), "markup");
            }
        }
        census.record(key, "markup");
    }
    let literal_press = census
        .literal_window
        .filter(|_| authored.handlers.len == 1)
        .map(|tuple| crate::window_mode::bare_script(plan, tuple, &page.root_mode));
    if literal_press.is_some() {
        census.record("handler 0".into(), "script");
    } else if !*live
        && !census.native
        && page.active.node(
            plan,
            site,
            tag,
            Some(node.props),
            crate::active::form(plan),
            census,
        )
    {
        attrs.push_str(&format!(" data-{}=\"{}\"", props::ACTIVE_SITE_WORD, site.0));
    }
    attrs.push_if(page.selected_options.remove(&node.id), " selected");
    attrs.push_if(
        window.is_some() && node.props.str(PropId::AccessibilityRole).is_none(),
        " role=\"list\"",
    );
    let in_dialog = tag == "dialog";
    let hero_visible = interactive && !in_dialog;
    if let Some(role) = part.wrapper {
        let hidden =
            crate::control_emission::pick(grouped::excluded(node), r#" aria-hidden="true""#);
        page.html.push_str(&format!(
            r#"<div role="{role}" {}{hidden}{}>"#,
            grouped::WRAP,
            live_key('g')
        ));
    }
    let login = submit::cold(plan, site, census, qualified, &mut attrs);
    page.cold.login |= !*live && login.is_some() && census.embed.is_none();
    if form {
        if enabled && !crate::control::admission::outside(plan) {
            crate::control::admission::writer();
            page.cold.submit = true;
            attrs.push_str(" data-submit");
        }
        submit::open(&mut page.html, form_attrs, login.as_deref(), live_key('f'));
    }
    if census.development {
        page.elements
            .insert(path.clone(), range.expect("development ranges"));
    }
    page.html.push_str(&format!("<{tag}{attrs}"));
    if let Some((static_css, dyn_css)) = prefix_split {
        page.html
            .push_str(&census.css_sheet.html_prefix_attr(&static_css));
        page.html
            .push_str(&styles::html_css(&dyn_css, styles::HtmlCss::Attribute));
        page.html.push('"');
    } else if !css.is_empty() {
        if share && hoist == Hoist::Site {
            page.html.push_str(&census.css_sheet.html_attr(&css));
        } else {
            let css = styles::html_css(&css, styles::HtmlCss::Attribute);
            page.html.push_str(&format!(" style=\"{css}\""));
        }
    }
    // Group the attributes shared across rows before the item identifier.
    page.html.push_str(&row_id);
    page.html.push('>');
    if let Some(href) = region_link.filter(|_| collect_links) {
        record_region_link(&mut page.region_links, &href);
    }
    if hero_visible {
        props::record_hero_preload(plan, site.0 as usize, tag, &node, &mut page.hero_preloads);
    }
    if world {
        page.html.push_str(&crate::world::cold_canvas_html(
            plan,
            &authored,
            site.0 as usize,
            *live,
        ));
    }
    if tag == "select" {
        let chosen = runner.select_chosen(node.id).map(|choice| choice.view);
        page.selected_options.extend(chosen);
        page.html.push_str(&format!(
            "<option data-k=\"b{}{suffix}\" data-control-blank role=\"none\" hidden disabled{}></option>",
            site.0,
            if chosen.is_none() { " selected" } else { "" }
        ));
    }
    if let Some(art) = symbol {
        page.html.push_str(&art.content);
    }
    let void = nodes::is_void(tag);
    let mut close = crate::control_emission::optional(!void, || format!("</{tag}>"));
    close.push_if(login.is_some(), submit::BUTTON);
    close.push_if(form, "</form>");
    close.push_if(part.wrapper.is_some(), "</div>");
    if void || cold_mount && window.is_none() {
        page.html.push_str(&close);
        return Ok(None);
    }
    if !cold_mount {
        if tag == "textarea" {
            crate::control::textarea_markup(&mut page.html, node.props.str(PropId::Value));
        } else if let Some(markup) = row.or(constant.as_ref()) {
            census.layout_defaults.markdown.include(markup);
            let links = collect_links.then_some((*plan, &mut page.region_links));
            // Content::data gives baked children keys local to their row.
            let suffix = if row.is_some() { "" } else { &suffix };
            page.html
                .push_str(&markup.html(live.then_some((site.0 as usize, suffix)), links));
        } else if matches!(
            node.node_type,
            NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
        ) {
            page.html
                .push_str(&escape(node.props.str(PropId::Text).unwrap_or("")));
        }
    }
    Ok(Some(OpenElement {
        close,
        collect_links,
        interactive,
        label: label.is_some(),
        saved_preloads: in_dialog.then(|| page.hero_preloads.len()),
        literal_press,
        enabled,
        window,
    }))
}

fn emit_checked(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
) -> Result<(), Box<Diagnostic>> {
    let Some(OpenElement {
        close,
        collect_links,
        interactive,
        label,
        saved_preloads,
        literal_press,
        enabled,
        window,
    }) = open(node, page, context, collect_links, interactive)?
    else {
        return Ok(());
    };
    if let Some(window) = window {
        emit_window(node, page, context, collect_links, interactive, window)?;
        page.html.push_str(&close);
        return Ok(());
    }
    for (index, child) in node.child_nodes().enumerate() {
        if label {
            page.html
                .push_str(&escape(child.props.str(PropId::Text).unwrap_or("")));
            continue;
        }
        emit(child, index, page, context, collect_links, interactive);
    }
    if let Some(len) = saved_preloads {
        page.hero_preloads.truncate(len);
    }
    page.html.push_str(&close);
    if let Some(script) = literal_press {
        page.inline_press |= enabled && !script.is_empty();
        page.has_inline_script |= !script.is_empty();
        page.html.push_str(&script);
    }
    Ok(())
}

fn emit_window(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    collect_links: bool,
    interactive: bool,
    window: crate::list_window::Window,
) -> Result<(), Box<Diagnostic>> {
    let runner = context.runner;
    let collection = runner
        .collection(node.id)
        .ok_or_else(|| unsupported("A baked window needs its list snapshot"))?;
    let total = collection.count;
    if total == 0 {
        return Ok(());
    }
    page.html.push_str(&format!(
        "<div data-k=\"window-rail\" style=\"position:relative;overflow-anchor:none;flex:none;height:{}px\">",
        total as f64 * window.pitch
    ));
    let mut occurrences = BTreeMap::new();
    let limit = window.cold_count(total);
    for row in collection.rows.iter().take_while(|row| row.index < limit) {
        page.window_baked = true;
        let index = row.index;
        let child = runner
            .view_node(row.root)
            .ok_or_else(|| unsupported("A baked row needs its authored root"))?;
        let key = runner
            .view_occurrences(child.id)
            .rev()
            .find_map(|step| match step {
                Row(_, key, _) => Some(crate::resource::row_key(key)),
                Component(_) | Fill(..) => None,
            })
            .ok_or_else(|| unsupported("A baked row needs its item key"))?;
        let ordinal = occurrences.entry(key.clone()).or_insert(0);
        page.html.push_str(&format!(
            "<div role=\"listitem\" aria-posinset=\"{}\" aria-setsize=\"{total}\" data-window-item=\"{}:{ordinal}\"",
            index + 1, escape(&key),
        ));
        *ordinal += 1;
        if !window.measured {
            page.html.push_str(&format!(
                " style=\"position:absolute;inset-inline:0;top:{}px\"",
                index as f64 * window.pitch,
            ));
        } else if crate::list_window::contains_margin(child) {
            page.html.push_str(" style=\"display:flow-root\"");
        }
        page.html.push('>');
        emit(child, index, page, context, collect_links, interactive);
        page.html.push_str("</div>");
    }
    page.html.push_str("</div>");
    Ok(())
}

pub(crate) fn unsupported(message: impl Into<String>) -> Diagnostic {
    refusal(
        STATIC,
        message,
        "Remove the named feature, or add its static projection to the element table",
    )
}

/// A pressable is the platform's button without its look (LLP 1172.023.000 §1).
pub(crate) const RESET: &str = "background:none;border:0;padding:0;font:inherit;color:inherit;";

pub(crate) use styles::{node_styles as styles, STYLES};

pub(crate) fn boot(
    plan: exact_plan::Plan,
    route: &str,
) -> Result<DevStyleSnapshot, Box<Diagnostic>> {
    project_static_snapshot_at(&plan, route, None, &[])
        .map_err(|e| unsupported(format!("Static settlement failed: {e}")).into())
}

pub(crate) use nodes::heading_tag;
