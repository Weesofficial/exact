use crate::control_emission::pick;
use crate::events::Template;
pub(crate) use crate::plan::literal_string as literal_value;
use crate::{census::Census, plan::Plan, projection::props};
use exact_core_engine::{DevStyleSnapshot, SsrNode};
use exact_kernel_style::PropId;
use exact_plan::{Items, Value};

const SPLIT_MINIMUM_PX: u16 = 900;

pub(crate) fn pane(plan: &Plan, site: usize) -> bool {
    props::has_prop(plan, site, PropId::NavigationKey)
        && !props::has_prop(plan, site, PropId::NavigationBack)
}

// A shared component body has no binding for the caller's visit. Only a use
// directly in the stack supplies a pane. An intervening element owns it instead.
pub(crate) fn visit_depth(plan: &Plan, site: &exact_plan::ComponentUsesRow) -> Option<u64> {
    if plan.route_splits.is_empty() || site.parent.is_some() {
        return None;
    }
    for (depth, (_, id)) in plan.arm_path(site.arm).enumerate() {
        let region = plan.region(id);
        if region.kind == exact_plan::RegionKind::Each {
            return crate::route_scroll::entries(plan, id, false).map(|_| depth as u64);
        }
        if region.parent.is_some() {
            break;
        }
    }
    None
}

pub(crate) fn cold_component_key(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
    site: exact_plan::NodesId,
) -> Option<exact_kernel_style::PropValue> {
    use exact_core_engine::style_snapshot::SsrOccurrence::{Component, Fill, Row};
    if plan.route_splits.is_empty()
        || node.props.str(PropId::NavigationKey).is_some()
        || crate::mode::parent(plan, &plan.node(site)).is_some()
    {
        return None;
    }
    let mut visit = false;
    for step in runner.view_occurrences(node.id).rev() {
        match step {
            Component(id) => visit = visit_depth(plan, plan.component_use(id)).is_some(),
            Row(region, Value::Number(id), _) if visit => {
                // A slot fill has its caller's frames but a different DOM parent.
                let stack = plan.region(region);
                let host = crate::mode::dom_parent(plan, stack.parent, stack.arm);
                return (node.parent.and_then(|id| runner.view_site(id)) == host)
                    .then(|| id.to_string().into());
            }
            Row(..) => return None,
            Fill(..) => {}
        }
    }
    None
}

pub(crate) fn cold_shell_top(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
    covered: impl Fn(exact_plan::NodesId, Option<&str>) -> bool,
) -> bool {
    node.child_nodes().any(|child| {
        let Some(site) = runner.view_site(child.id) else {
            return false;
        };
        let shared = cold_component_key(plan, runner, &child, site);
        let key = child
            .props
            .str(PropId::NavigationKey)
            .or_else(|| shared.as_ref()?.as_str());
        key.is_some() && !covered(site, key)
    })
}

pub(crate) fn default_binding(
    plan: &exact_plan::Plan,
    prop: PropId,
    expr: exact_plan::Code,
) -> bool {
    browser_default(prop, || literal_value(plan, expr))
}

pub(crate) fn browser_default<'a>(
    property: PropId,
    value: impl FnOnce() -> Option<&'a str>,
) -> bool {
    match property {
        PropId::NavigationSplit => value() == Some("none"),
        PropId::NavigationHistory => value() == Some("back forward"),
        _ => false,
    }
}

pub(crate) fn width(plan: &Plan, site: usize) -> Option<f64> {
    if !pane(plan, site) {
        return None;
    }
    let width = props::direct(plan, site, PropId::NavigationSplit)?
        .trim()
        .parse::<f64>()
        .ok()?;
    (width > 0.0 && width.is_finite()).then_some(width)
}

pub(crate) fn bound_width(plan: &Plan, site: usize) -> bool {
    pane(plan, site)
        && props::binding(plan, site, PropId::NavigationSplit)
            .is_some_and(|b| literal_value(plan, b.expr).is_none())
}

pub(crate) fn pane_width(plan: &Plan, site: usize, attrs: &mut Vec<String>) -> bool {
    if let Some(width) = width(plan, site) {
        attrs.push(format!("'data-route-list':splitActive?'{width}':''"));
    } else if bound_width(plan, site) {
        attrs.push("'data-route-width':splitActive||null".into());
    } else {
        return false;
    }
    true
}

pub(crate) fn pane_row(row: String, key: Option<String>, width: Option<String>) -> String {
    if let Some(value) = width {
        format!("((splitActive)=>({row}))(routeWidth({value}))")
    } else if let Some(key) = key {
        format!("((splitActive)=>({row}))(String(nav.stack[0][0])===({key}))")
    } else {
        row
    }
}

pub(crate) fn bound(plan: &Plan) -> bool {
    *plan.facts.bound_split.get_or_init(|| {
        has_declaration(plan) && (0..plan.nodes.len()).any(|i| bound_width(plan, i))
    })
}

pub(crate) fn is_placeholder(plan: &Plan, site: usize) -> bool {
    props::direct(plan, site, PropId::NavigationSplit) == Some("placeholder")
}

pub(crate) fn push_placeholder_attr(
    split: bool,
    plan: &Plan,
    site: usize,
    prop: PropId,
    attrs: &mut Vec<String>,
) {
    if split && prop == PropId::NavigationSplit && is_placeholder(plan, site) {
        attrs.push("'data-route-split-empty':''".into());
    }
}

pub(crate) fn selected(plan: &Plan) -> bool {
    plan.router.is_some()
        && (bound(plan)
            || !plan.route_splits.is_empty()
            || has_declaration(plan)
                && (0..plan.nodes.len()).any(|site| width(plan, site).is_some()))
}

/// Unified split-activation predicate (`LLP 1212.002` D4): active on standalone
/// and `--embed` builds, suppressed only for light-DOM `--fragment` snippets.
pub(crate) fn active(plan: &Plan, census: &Census) -> bool {
    census.fragment.is_none() && selected(plan)
}

/// True when any declarative split pane opts into user resizing (`minPane`/`maxPane`).
pub(crate) fn has_resizable(plan: &Plan) -> bool {
    plan.route_splits.iter().any(|s| s.max_pane > s.min_pane)
}

/// Keep the dividers, which are no rows, when the row patch reads its children.
pub(crate) fn keep_rails(dom: &mut String) -> Result<(), String> {
    // A style write clears the measured widths. A layout read before the
    // commit would then clamp a strip against the default divider position.
    dom.before("if(row.text!==undefined){", "routeSplitRestore(node);")?;
    let record = "old.set(old.has(n.dataset.k)?Symbol():n.dataset.k,n);";
    if dom.contains(record) {
        dom.before(record, "if(n.dataset.routeSplitRail===undefined)")?;
    } else {
        dom.patch(
            "const old=new Map(Array.from(parent.children,n=>[n.dataset.k,n]));",
            "const old=new Map(Array.from(parent.children).filter(n=>n.dataset.routeSplitRail===undefined).map(n=>[n.dataset.k,n]));",
        )?;
    }
    dom.after(
        "for(const row of rows){",
        "while(cursor&&cursor.dataset.routeSplitRail!==undefined)cursor=cursor.nextElementSibling;",
    )?;
    Ok(())
}

fn has_declaration(plan: &Plan) -> bool {
    crate::plan::has_prop(plan.bindings.iter(), PropId::NavigationSplit)
}

pub(crate) fn unwitnessed(
    plan: &Plan,
    documents: &[(String, String)],
) -> Result<Option<usize>, Box<exact_diag::Diagnostic>> {
    if plan.router.is_none() || !has_declaration(plan) {
        return Ok(None);
    }
    let mut missing: std::collections::BTreeSet<_> = (0..plan.nodes.len())
        .filter(|&site| width(plan, site).is_some())
        .collect();
    for (url, _) in documents {
        if missing.is_empty() {
            break;
        }
        let runner = crate::projection::boot(exact_plan::Plan::clone(plan), url)?;
        let mut nodes = runner.roots();
        while let Some(id) = nodes.pop() {
            let node = runner.view_node(id).expect("a mounted node");
            nodes.extend(node.child_nodes().map(|child| child.id));
            if let Some(site) = runner.view_site(id) {
                let site = site.0 as usize;
                if missing.contains(&site) {
                    if !stack_root(&node, &runner) {
                        return Ok(Some(site));
                    }
                    missing.remove(&site);
                }
            }
        }
    }
    Ok(missing.first().copied())
}

pub(crate) fn owns_property(plan: &Plan, site: usize, property: PropId) -> bool {
    property == PropId::NavigationSplit
        && (width(plan, site).is_some()
            || bound_width(plan, site)
            || is_placeholder(plan, site)
            || pane(plan, site) && props::direct(plan, site, property) == Some("none"))
}

/// True when `site` is a route pane carrying a `navigationPresentation` binding (literal or
/// conditional, e.g. `navigationPresentation="modal"` or `navigationPresentation=(e.name=="add"?"modal":"")`).
pub(crate) fn owns_modal_presentation(plan: &Plan, site: usize) -> bool {
    pane(plan, site) && props::has_prop(plan, site, PropId::NavigationPresentation)
}

/// True when any route pane in `plan` authors `navigationPresentation`.
pub(crate) fn has_route_modal(plan: &Plan) -> bool {
    plan.router.is_some() && (0..plan.nodes.len()).any(|site| owns_modal_presentation(plan, site))
}

pub(crate) fn has_form_width(plan: &Plan) -> bool {
    !plan.route_form_widths.is_empty()
}

// The sheet stylesheet applies to siblings too. Keep a fitted first stop
// independent of whether that route requests a width.
fn sheet_rows<'a>(plan: &'a Plan<'a>, site: usize) -> impl Iterator<Item = (&'a str, f64, bool)> {
    let mut sizes = plan.route_form_widths.iter().peekable();
    let infer = !props::has_prop(plan, site, PropId::NavigationDetent);
    plan.routes
        .iter()
        .enumerate()
        .filter_map(move |(i, route)| {
            let width = sizes
                .next_if(|s| s.route.0 as usize == i)
                .map_or(0., |s| s.width);
            let fit = infer && plan.sheet_stops(route).next() == Some("fit-content");
            (width > 0. || fit).then(|| (plan.str(route.name), width, fit))
        })
}

const MODAL: &str = "[navigationpresentation=modal]";

pub(crate) fn sheet_selector(plan: &Plan) -> Option<&'static str> {
    plan.router?;
    if crate::plan::has_prop(plan.view_bindings(), PropId::NavigationDetent) {
        Some(MODAL)
    } else {
        // A width alone must not turn unrelated modal pages into cards.
        has_form_width(plan).then_some(
            "[navigationpresentation=modal]:where([data-sheet-width],[navigationdetent])",
        )
    }
}

pub(crate) fn sheet_style(plan: &Plan, selector: &str) -> String {
    use std::fmt::Write;
    let css = include_str!("route-sheet.css");
    if !has_form_width(plan) {
        return css.replace("var(--sheet-width,35rem)", "35rem");
    }
    let mut out = css.replace(MODAL, selector);
    let mut seen = std::collections::BTreeSet::new();
    for size in &plan.route_form_widths {
        let width = size.width;
        if !seen.insert(width.to_bits()) {
            continue;
        }
        let _ = writeln!(
            out,
            r#"[data-sheet-width="{width}"]{{--sheet-width:{width}px}}"#
        );
    }
    out
}

pub(crate) fn form_attrs(
    plan: &Plan,
    site: usize,
    code: exact_plan::Code,
    scope: &crate::expr::Scope,
    key: &str,
) -> String {
    if !has_form_width(plan) || !owns_modal_presentation(plan, site) {
        return String::new();
    }
    let mut rows = serde_json::Map::new();
    for (name, width, fitted) in sheet_rows(plan, site) {
        let mut row = serde_json::json!({});
        if width > 0. {
            row["data-sheet-width"] = width.to_string().into();
        }
        if fitted {
            row["navigationdetent"] = "fit-content".into();
        }
        rows.insert(name.to_owned(), row);
    }
    let forms = serde_json::Value::Object(rows);
    let entry = crate::route_scroll::entry_depth(plan, code).and_then(|depth| {
        crate::route_scroll::entries(plan, scope.frame_region(depth)?, false)?;
        scope.row_item(plan, depth)
    });
    let name = match entry {
        Some(item) => format!("{item}[1]"),
        None if top_only(plan) => {
            format!("(id=>String(routeTop()[0])===id?routeTop()[1]:null)({key})")
        }
        None if super::expanded(plan) => format!(
            "(id=>{{for(const [,s] of nav[1])for(const v of s)\
             if(String(v[0])===id)return v[1]}})({key})"
        ),
        None => format!("(id=>nav.stack.find(v=>String(v[0])===id)?.[1])({key})"),
    };
    let clear = pick(
        !props::has_prop(plan, site, PropId::NavigationDetent),
        ",navigationdetent:null",
    );
    format!(",'data-sheet-width':null{clear},...$p==='modal'&&({forms})[{name}]")
}

// Cold regions and stateless URL readers expose just one visit. A fixed
// document that reads only the top visit needs no serialized stack either.
pub(crate) fn top_only(plan: &Plan) -> bool {
    if plan.facts.cold_region.is_some() {
        return true;
    }
    if super::activated(plan, plan.facts.development) {
        return !plan.facts.development && !super::stateful(plan);
    }
    let ops = crate::active::reached(plan);
    ops.top && !ops.stack && !ops.record
}

pub(crate) fn modal_attrs(value: &str, key: &str, role: bool, sizing: &str) -> String {
    let dialog = pick(!role, ",role:m?'dialog':null,'aria-modal':m?'true':null");
    // A stack row can already bind v in the size expression.
    let mode = if sizing.is_empty() { "v" } else { "$p" };
    format!("...(({mode},m={mode}==='modal'||{mode}==='sheet'||{mode}==='fullscreen')=>({{navigationpresentation:{mode},'data-route-modal':m?{key}:null{dialog}{sizing}}}))({value})")
}

/// Compact Escape-key dismissal runtime for modal route panes (`LLP 1245`, P9: 0 B when unused).
pub(crate) fn modal_escape_js(plan: &Plan) -> String {
    let modal = pick(crate::events::modal_keys(plan), "e._keyModal||");
    format!("addEventListener('keydown',e=>{{if(e.key!=='Escape'||e.defaultPrevented||{modal}r.querySelector('dialog:modal,:popover-open'))return;if(r.querySelector('[data-route-modal]:not([inert])')){{e.preventDefault();turn(()=>{{nav=routeMove('back',nav);}});}}}});")
}

/// Append cold HTML attributes for a modal route pane (`data-route-modal`, `role="dialog"`, `aria-modal="true"`).
pub(crate) fn append_cold_modal_attrs(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    site: usize,
    node: &exact_core_engine::SsrNode<'_>,
    attrs: &mut String,
) {
    if owns_modal_presentation(plan, site)
        && node
            .props
            .str(PropId::NavigationPresentation)
            .is_some_and(|v| matches!(v, "modal" | "sheet" | "fullscreen"))
    {
        attrs.push_str(" data-route-modal=\"\"");
        if let Some(key) = node.props.str(PropId::NavigationKey).filter(|_| {
            node.props.str(PropId::NavigationPresentation) == Some("modal") && has_form_width(plan)
        }) {
            let name = tabs(plan, runner).and_then(|tabs| {
                tabs.flat_map(|tab| tab.stack.iter())
                    .find(|visit| visit_key(visit).as_deref() == Some(key))
                    .and_then(visit_route_name)
            });
            if let Some((_, width, fit)) =
                sheet_rows(plan, site).find(|(route, _, _)| Some(*route) == name)
            {
                if width > 0. {
                    attrs.push_str(&format!(r#" data-sheet-width="{width}""#));
                }
                attrs.push_if(fit, " navigationdetent=\"fit-content\"");
            }
        }
        attrs.push_if(
            node.props.str(PropId::AccessibilityRole).is_none(),
            " role=\"dialog\" aria-modal=\"true\"",
        );
    }
}

fn threshold(split: &exact_plan::RouteSplitsRow) -> u32 {
    match split.min_width {
        0 => exact_route::ViewportGeometry::COMPACT_MAX_PX,
        width => width,
    }
}

fn min_query(plan: &Plan) -> String {
    let min_px = plan
        .route_splits
        .iter()
        .map(threshold)
        .min()
        .unwrap_or(u32::from(SPLIT_MINIMUM_PX));
    format!("(min-width:{min_px}px)")
}

// A cold list cannot carry HTML inert because it may open wide. Where CSS
// interactivity is unavailable, hide focus targets without expanding rows
// or columns that the table layout has collapsed.
const LIST_COVER: &str = "clip-path:polygon(0 0)!important;interactivity:inert!important;\
@supports not (interactivity:inert){:is(&,& *):not(thead,tbody,tfoot,tr,col,colgroup){visibility:hidden!important}}";

pub(crate) fn style_for(plan: &Plan, embed: bool) -> String {
    if !selected(plan) {
        return String::new();
    }
    // Only the split's inline axis is fixed. Leave content height intrinsic.
    let container = pick(
        plan.facts.container_units.get(),
        "container-type:inline-size;",
    );
    let sheet = sheet_selector(plan).filter(|_| !embed);
    let sheet_ex = sheet.map_or_else(String::new, |s| format!(",:has(+[data-route-top=true]{s})"));
    if !plan.route_splits.is_empty() {
        #[derive(Default)]
        struct Layout {
            widths: Vec<u32>,
            nested: Vec<(u32, u32, u32)>,
        }
        let mut by_min = std::collections::BTreeMap::<_, Layout>::new();
        for split in &plan.route_splits {
            let layout = by_min.entry(threshold(split)).or_default();
            if !layout.widths.contains(&split.width) {
                layout.widths.push(split.width);
            }
        }
        let sheet_not = sheet.map_or_else(String::new, |s| {
            format!(":not(:has(+[data-route-top=true]{s}))")
        });
        let mut style = format!(
            "@layer{{[data-route-top]{{transition-behavior:normal!important}}\
[data-route-top=false]:not([data-route-list]{sheet_ex}){{clip-path:polygon(0 0)!important;interactivity:inert!important}}"
        );
        for min_w in by_min.keys() {
            let rule = format!(
                "@container exact-split (width<{min_w}px){{[data-route-list][data-route-min=\"{min_w}\"][data-route-top=false]{sheet_not}{{{LIST_COVER}}}}}"
            );
            if embed {
                style.push_str(&rule);
            } else {
                style.push_str(&format!(
                    "@media not (horizontal-viewport-segments:2){{{rule}}}"
                ));
            }
        }
        style.push_if(!embed, "@media (horizontal-viewport-segments:2){[data-route-col=\"0\"][data-route-split-fold-hide]{clip-path:polygon(0 0)!important;interactivity:inert!important}}");
        style.push_str(
            "}[data-route-top=false]{visibility:hidden;pointer-events:none}\
[data-route-split-empty]{display:none}\
[data-route-split-host],:has(>[data-exact-visit]){container:exact-split/inline-size;min-inline-size:0}",
        );
        let resizable = has_resizable(plan);
        if resizable {
            style.push_str(
                "[data-route-split-rail]{position:absolute;inset:0;pointer-events:none;z-index:2}\
[data-route-split-sep]{position:absolute;top:0;bottom:0;inline-size:8px;margin-inline-start:-4px;cursor:col-resize;pointer-events:auto;touch-action:none;user-select:none}\
[data-route-split-sep]:focus-visible{outline:2px solid currentColor;outline-offset:-2px}",
            );
        }
        // Collect nested (col 0 -> col 1) split pairs for zero-CLS 3-pane cold SSR fallback.
        for parent in &plan.route_splits {
            for child in &plan.route_splits {
                if parent.route != child.route
                    && super::declared_ancestors(plan, child.route.0 as usize)
                        .any(|i| i == parent.route.0 as usize)
                {
                    let entry = &mut by_min.entry(threshold(child)).or_default().nested;
                    let tuple = (parent.width, threshold(parent), child.width);
                    if !entry.contains(&tuple) {
                        entry.push(tuple);
                    }
                }
            }
        }
        for (min_w, Layout { widths, nested }) in by_min {
            style.push_str(&format!("@container exact-split (min-width:{min_w}px){{"));
            for w in widths {
                let selector = format!("[data-route-list=\"{w}\"][data-route-min=\"{min_w}\"]");
                let list = format!("{selector}[data-route-top=false]");
                let top = format!("{selector}[data-route-top=true]");
                let list_empty = format!("{top}:has(~[data-route-split-empty])");
                let detail = format!("{list}~[data-route-top=true]:not([data-route-modal])");
                let empty = format!("{top}~[data-route-split-empty]");
                style.push_str(&format!(
                    "{list},{list_empty},{detail},{empty}{{{container}position:absolute!important;box-sizing:border-box!important;min-inline-size:0!important;max-inline-size:none!important}}\
{list},{list_empty}{{visibility:visible;pointer-events:auto;inset-inline-start:var(--exact-col-offset,0px)!important;inset-inline-end:auto!important;inline-size:var(--exact-col-width,{w}px)!important}}\
{detail}{{inset-inline-start:var(--exact-detail-offset,{w}px)!important;inset-inline-end:0!important;inline-size:auto!important}}\
{empty}{{display:block!important;inset-inline-start:var(--exact-detail-offset,{w}px)!important;inset-inline-end:0!important;inline-size:auto!important}}"
                ));
            }
            for (pw, pmin, cw) in nested {
                let p_sel = format!(
                    "[data-route-list=\"{pw}\"][data-route-min=\"{pmin}\"][data-route-col=\"0\"][data-route-top=false]"
                );
                let child = format!(
                    "[data-route-list=\"{cw}\"][data-route-min=\"{min_w}\"][data-route-col=\"1\"]"
                );
                let c_sel = format!("{child}[data-route-top=false]");
                let c_top = format!("{child}[data-route-top=true]");
                let sum = pw + cw;
                style.push_str(&format!(
                        "{p_sel}~{c_sel},{p_sel}~{c_top}:has(~[data-route-split-empty]){{inset-inline-start:var(--exact-col-offset,{pw}px)!important;inline-size:var(--exact-col-width,{cw}px)!important;visibility:visible;pointer-events:auto}}\
{p_sel}~{c_sel}~[data-route-top=true]:not([data-route-modal]),{p_sel}~{c_top}~[data-route-split-empty]{{inset-inline-start:var(--exact-detail-offset,{sum}px)!important}}"
                    ));
            }
            style.push('}');
        }
        // Standalone builds only: dual-screen foldable viewport segments (`LLP 1212.002` D2).
        if !embed {
            let hide_rail = pick(resizable, "[data-route-split-rail]{display:none!important}");
            style.push_str(&format!(
                "@media (horizontal-viewport-segments:2){{\
[data-route-list][data-route-top=false],[data-route-list][data-route-top=true]:has(~[data-route-split-empty]){{{container}position:absolute!important;box-sizing:border-box!important;visibility:visible;pointer-events:auto;inset-inline:auto!important;left:env(viewport-segment-left 0 0)!important;width:env(viewport-segment-width 0 0)!important}}\
[data-route-list][data-route-top=false]~[data-route-top=true]:not([data-route-modal]),[data-route-list][data-route-top=true]~[data-route-split-empty]{{{container}display:block!important;position:absolute!important;box-sizing:border-box!important;inset-inline:auto!important;left:env(viewport-segment-left 1 0)!important;width:env(viewport-segment-width 1 0)!important}}\
:dir(rtl) [data-route-list][data-route-top=false],:dir(rtl) [data-route-list][data-route-top=true]:has(~[data-route-split-empty]){{left:env(viewport-segment-left 1 0)!important;width:env(viewport-segment-width 1 0)!important}}\
:dir(rtl) [data-route-list][data-route-top=false]~[data-route-top=true]:not([data-route-modal]),:dir(rtl) [data-route-list][data-route-top=true]~[data-route-split-empty]{{left:env(viewport-segment-left 0 0)!important;width:env(viewport-segment-width 0 0)!important}}\
[data-route-col=\"0\"][data-route-split-fold-hide]{{visibility:hidden!important;pointer-events:none!important}}{hide_rail}}}"
            ));
        }
        return style;
    }
    // An explicitly visible child can paint and take focus inside a hidden ancestor.
    let covered = "[data-route-list][data-route-top=false]";
    let width_ex = pick(bound(plan), "[data-route-width],");
    let mut style = format!(
        "@layer{{[data-route-top]{{transition-behavior:normal!important}}\
[data-route-top=false]:not({width_ex}[data-route-list]{sheet_ex}){{clip-path:polygon(0 0)!important;interactivity:inert!important}}\
@media (width<{SPLIT_MINIMUM_PX}px){{{covered}{{{LIST_COVER}}}}}}}\
[data-route-top=false]{{visibility:hidden}}"
    );
    let mut widths: Vec<_> = (0..plan.nodes.len())
        .filter_map(|site| width(plan, site))
        .collect();
    widths.sort_unstable_by(f64::total_cmp);
    widths.dedup();
    style.push_str(&format!("@media {}{{", min_query(plan)));
    for width in widths {
        let list = format!("[data-route-list=\"{width}\"][data-route-top=false]");
        let detail = format!("{list}~[data-route-top=true]:not([data-route-modal])");
        style.push_str(&format!(
            concat!(
                "{list},{detail}{{{container}position:absolute!important;box-sizing:border-box!important;",
                "min-inline-size:0!important;max-inline-size:none!important}}",
                "{list}{{visibility:visible;inset-inline-start:0!important;",
                "inset-inline-end:auto!important;inline-size:{width}px!important}}",
                "{detail}{{inset-inline-start:{width}px!important;",
                "inset-inline-end:0!important;inline-size:auto!important}}"
            ),
            container = container,
            list = list,
            detail = detail,
            width = width,
        ));
    }
    style.push('}');
    if bound(plan) {
        style.push_str(concat!(
            "[data-route-width]{visibility:visible;position:absolute!important;box-sizing:border-box;inline-size:var(--route-width)!important;inset-inline-end:auto!important}",
            "[data-route-width]~[data-route-top=true]:not([data-route-modal]){position:absolute!important;inset-inline-start:var(--route-width)!important}",
            "[data-route-split-empty]{display:none!important}",
            "[data-route-width][data-route-top=true]>[data-route-split-empty]{display:flex!important;position:absolute!important;box-sizing:border-box;inset-block:0;inset-inline-start:100%;inline-size:calc(100vw - var(--route-width))}"
        ));
    }
    style
}

pub(crate) struct RouteTab<'a> {
    selected: bool,
    pub router: &'a Value,
    pub name: &'a Value,
    pub index: usize,
    pub stack: &'a Items,
}

pub(crate) fn selected_tab<'a>(plan: &Plan, runner: &'a DevStyleSnapshot) -> Option<RouteTab<'a>> {
    tabs(plan, runner)?.find(|tab| tab.selected)
}

fn tabs<'a>(
    plan: &Plan,
    runner: &'a DevStyleSnapshot,
) -> Option<impl Iterator<Item = RouteTab<'a>>> {
    let slot = plan.slot(plan.router?);
    let router = runner.slot(plan.str(slot.name))?;
    let Value::Record(fields) = router else {
        return None;
    };
    let [tab, Value::List(tabs), ..] = &fields[..] else {
        return None;
    };
    Some(tabs.iter().enumerate().filter_map(move |(index, value)| {
        let Value::Record(row) = value else {
            return None;
        };
        let [name, Value::List(stack)] = &row[..] else {
            return None;
        };
        Some(RouteTab {
            selected: name == tab,
            router,
            name,
            index,
            stack,
        })
    }))
}

pub(crate) fn selected_stack<'a>(plan: &Plan, runner: &'a DevStyleSnapshot) -> Option<&'a Items> {
    Some(selected_tab(plan, runner)?.stack)
}

fn visit_key(value: &Value) -> Option<String> {
    let Value::Record(visit) = value else {
        return None;
    };
    let Value::Number(id) = visit.first()? else {
        return None;
    };
    Some(id.to_string())
}

fn visit_route_name(value: &Value) -> Option<&str> {
    let Value::Record(visit) = value else {
        return None;
    };
    visit.get(1)?.as_str()
}

/// Cold SSR column assignment for declarative `plan.route_splits` (`LLP 1212.002` D2).
/// Returns `(Some((width, min_width)) if this visit is a split list column, col_index, fold_hide)`.
fn cold_decl_split_info(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    key: &str,
    embed: bool,
) -> Option<(Option<(u32, u32)>, usize, bool)> {
    let stack = selected_stack(plan, runner)?;
    let split_for = |r_idx: usize| {
        plan.route_splits
            .iter()
            .find(|s| s.route.0 as usize == r_idx)
    };
    let route_idx = |name: &str| plan.routes.iter().position(|r| plan.str(r.name) == name);
    let mut column = 0;
    let mut owner = None;
    let mut previous = None;
    let mut found = None;
    for (i, entry) in stack.iter().enumerate() {
        let route = visit_route_name(entry).and_then(route_idx);
        if let Some(index) = route {
            // Only a column's first route can open the next column.
            if column < 2
                && previous == owner
                && previous.is_some_and(|prev| {
                    split_for(prev).is_some()
                        && super::declared_ancestors(plan, index).any(|i| i == prev)
                })
            {
                column += 1;
                owner = None;
            }
            owner.get_or_insert(index);
            previous = route;
        }
        if found.is_none() && visit_key(entry).as_deref() == Some(key) {
            found = Some((i + 1 == stack.len(), route.map_or(0, |_| column), route));
        }
    }
    let (top, selected, route) = found?;
    let spec = route
        .filter(|_| top || selected < column)
        .and_then(split_for)
        .map(|s| (s.width, threshold(s)));
    let fold_hide = !embed && !top && spec.is_some() && selected == 0 && column >= 2;
    Some((spec, selected, fold_hide))
}

/// A covered list can still paint beside its detail at the wide breakpoint.
pub(crate) fn append_cold_split_attrs(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    key: Option<&str>,
    embed: bool,
    covered: bool,
    list: Option<f64>,
    attrs: &mut String,
) -> bool {
    use std::fmt::Write;
    let decl_info = key
        .filter(|_| !plan.route_splits.is_empty())
        .and_then(|key| {
            let _ = write!(
                attrs,
                r#" data-exact-visit="{}""#,
                crate::projection::escape(key)
            );
            cold_decl_split_info(plan, runner, key, embed)
        });
    let _ = write!(attrs, " data-route-top=\"{}\"", !covered);
    if let Some((spec, col, fold_hide)) = decl_info {
        if let Some((w, min_w)) = spec {
            let _ = write!(attrs, " data-route-list=\"{w}\" data-route-min=\"{min_w}\"");
        }
        let _ = write!(attrs, " data-route-col=\"{col}\"");
        attrs.push_if(fold_hide, " data-route-split-fold-hide=\"\"");
        return spec.is_some();
    }
    if let Some(width) = list {
        let _ = write!(attrs, " data-route-list=\"{width}\"");
    }
    list.is_some()
}

pub(crate) fn cold_root(plan: &Plan, runner: &DevStyleSnapshot) -> Option<String> {
    visit_key(selected_stack(plan, runner)?.first()?)
}

pub(crate) fn cold_modal(plan: &Plan, node: &SsrNode<'_>, runner: &DevStyleSnapshot) -> bool {
    let Some(stack) = selected_stack(plan, runner) else {
        return false;
    };
    let above: std::collections::HashSet<_> = stack.iter().skip(1).filter_map(visit_key).collect();
    node.parent
        .and_then(|id| runner.view_node(id))
        .is_some_and(|parent| {
            parent.child_nodes().any(|pane| {
                pane.props.str(PropId::NavigationPresentation) == Some("modal")
                    && pane
                        .props
                        .str(PropId::NavigationKey)
                        .is_some_and(|key| above.contains(key))
            })
        })
}

pub(crate) fn stack_root(node: &SsrNode<'_>, runner: &DevStyleSnapshot) -> bool {
    node.props
        .str(PropId::NavigationKey)
        .and_then(|key| key.parse().ok())
        .is_some_and(|id| {
            runner.visit_location(id).is_some() && runner.location_beneath(id).is_none()
        })
}

fn fnv1a64_hex(seed: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in seed.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn pane_app_hash(plan: &Plan, app_id: Option<&str>) -> String {
    if let Some(id) = app_id.filter(|s| !s.is_empty()) {
        return fnv1a64_hex(id);
    }
    let mut sig = String::new();
    for r in &plan.routes {
        sig.push_str(plan.str(r.name));
        sig.push(':');
        sig.push_str(plan.str(r.pattern));
        sig.push(';');
    }
    fnv1a64_hex(&sig)
}

pub(crate) fn runtime_for(
    plan: &Plan,
    development: bool,
    controls: bool,
    embed: bool,
    app_id: Option<&str>,
) -> String {
    if !selected(plan) {
        return String::new();
    }
    let decl_split = !plan.route_splits.is_empty();
    let resizable = decl_split && has_resizable(plan);
    let fold_enabled = decl_split && !embed;
    let mut js = format!("const routeSplitMedia=matchMedia('{}');", min_query(plan));
    if decl_split {
        let mut splits = serde_json::Map::new();
        for s in &plan.route_splits {
            if let Some(row) = plan.routes.get(s.route.0 as usize) {
                let entry = if resizable {
                    serde_json::json!([s.width, threshold(s), s.min_pane, s.max_pane])
                } else {
                    serde_json::json!([s.width, threshold(s)])
                };
                splits.insert(plan.str(row.name).to_owned(), entry);
            }
        }
        js.push_str(&format!(
            "const routeSplits={}",
            serde_json::Value::Object(splits)
        ));
        js.push_if(
            fold_enabled,
            ",routeFoldMedia=matchMedia('(horizontal-viewport-segments:2)')",
        );
        if resizable {
            js.push_str(&format!(
                ",routeSplitKeyPrefix='exact:pane:{}:'",
                pane_app_hash(plan, app_id)
            ));
        }
        js.push(';');
    }
    let has_modal = has_route_modal(plan)
        || plan
            .routes
            .iter()
            .any(|r| r.presentation != exact_plan::RoutePresentation::Push);
    js.push_str(&crate::output::split_input_js(plan));
    // Tabs keep their visits mounted. The split's host is the parent of the current stack's first
    // one, and `split-tabs` releases the lists of the other stacks.
    let mut source = include_str!("route-split.js").to_owned();
    // Inner markers (`split-tabs`, `split-fold`, `split-resize`) MUST expand before enclosing `split-decl`.
    for (choice, selected) in [
        // A field named style shadows its form's CSS declaration.
        (
            "split-form",
            decl_split
                && plan
                    .view_nodes()
                    .any(|(_, node)| crate::active::events::form(plan, &node)),
        ),
        ("split-tabs", super::tab_contexts(plan)),
        ("split-bound", bound(plan)),
        ("split-fold", fold_enabled),
        ("split-resize", resizable),
        ("split-decl", decl_split),
        ("split-modal", has_modal),
        ("split-scopes", crate::bindings::scoped(plan)),
        ("split-inert", crate::output::covered_inert(plan)),
        ("split-embed", embed),
        ("split-control", controls),
        (
            "split-position",
            !crate::route_scroll::scroll_kinds(plan).is_empty(),
        ),
        ("split-reading", development),
    ] {
        source = super::select_template(&source, choice, selected);
    }
    js.push_script(&source);
    js
}
