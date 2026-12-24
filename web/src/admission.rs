#[path = "auth.rs"]
pub(crate) mod auth;
#[path = "clock.rs"]
pub(crate) mod clock;

use crate::plan::Plan;
use exact_diag::Diagnostic;
use std::path::Path;

use crate::{
    diagnostic::{input_error, refusal, unsupported, STATIC},
    provenance,
};

/// Check a saved or unsaved Contract entry with the release web publisher.
pub fn check_source(entry: &Path, source: &str) -> Vec<Diagnostic> {
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(entry, source);
    check_session(entry, &mut session)
}

/// Run web admission against the editor's entry and imported buffers.
pub fn check_session(entry: &Path, session: &mut contract::CompileSession) -> Vec<Diagnostic> {
    let app = entry.parent().unwrap_or(Path::new("."));
    // The publisher uses a canonical root. The overlay itself may not exist on disk.
    let root = app.canonicalize().unwrap_or_else(|_| app.to_owned());
    let path = entry.file_name().map(|name| root.join(name));
    let entry = path.as_deref().unwrap_or(entry);
    let compiled = match session.compile_path_mapped_with_omissions(entry, false) {
        Ok(compiled) => compiled,
        Err(errors) => {
            return errors
                .into_iter()
                .map(|e| crate::diagnostic::compiler_refusal(e, entry, &root, Some(session)))
                .collect()
        }
    };
    let options = crate::Build {
        app: root.clone(),
        out: Default::default(),
        development: false,
        fragment: None,
    };
    let mut findings =
        match crate::prepare_checked(&options, &mut Default::default(), Some(&compiled)) {
            Err(errors) => errors,
            Ok(prepared) => {
                return prepared
                    .warnings
                    .into_iter()
                    .filter(|w| {
                        w.id == crate::app_data::types::SKIPPED.name
                            || w.id == crate::diagnostic::SHARE_TARGET.name
                            || w.id == crate::diagnostic::MOTION_IGNORED.name
                    })
                    .collect()
            }
        };

    // Published provenance includes the app directory. The check API returns
    // paths within the app, including sources supplied by an editor overlay.
    let parent = root.parent().unwrap_or(&root);
    let sources: std::collections::BTreeMap<_, _> = compiled
        .1
        .compiled_sources()
        .filter_map(|(file, _)| {
            Some((
                file.strip_prefix(parent).ok()?,
                file.strip_prefix(&root).ok()?,
            ))
        })
        .collect();
    for range in findings.iter_mut().flat_map(|f| {
        f.range
            .iter_mut()
            .chain(f.related.iter_mut().map(|r| &mut r.range))
    }) {
        if let Some(relative) = sources.get(Path::new(&range.file)) {
            range.file = relative.to_string_lossy().into_owned();
        }
    }
    findings
}

enum Source<'a> {
    Node(usize),
    Declaration(&'a str),
}

pub(crate) fn authored_account(manifest: &serde_json::Value) -> Result<(), Box<Diagnostic>> {
    if let Some((message, fix)) = contract::Manifest::web_account_refusal(manifest) {
        return Err(unsupported(message, fix));
    }
    Ok(())
}

pub(crate) fn authored_data(manifest: &serde_json::Value) -> Result<(), Box<Diagnostic>> {
    if let Some(words) = manifest["data"].as_array() {
        for word in words.iter().filter_map(serde_json::Value::as_str) {
            crate::projection::props::data_name(word)
                .map_err(input_error("Rename the word in app.json and Contract"))?;
        }
    }
    Ok(())
}

pub(crate) fn snapshot_data(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    route: &str,
    map: &contract::SourceMap,
    app: &Path,
) -> Result<(), Box<Diagnostic>> {
    use crate::projection::props;

    let mut selected = Plan::new(plan);
    selected.facts.route_arms = Some(crate::regions::selection(plan, runner));
    for (site, node) in plan.nodes.iter().enumerate() {
        if !crate::regions::included(&selected, node.parent, node.arm) {
            continue;
        }
        for binding in crate::plan::bindings(plan, &node).filter(props::dataset) {
            let scope = crate::expr::Scope::at_arm(plan, node.arm);
            let diagnostic = |why: String| {
                let mut diagnostic = refusal(
                    STATIC,
                    why,
                    format!("Make the value constant here or remove {route:?} from web.url_states"),
                );
                diagnostic.range = provenance::range(map, site, app).ok();
                Box::new(diagnostic)
            };
            let words =
                crate::expr::dataset::snapshot_words(plan, binding.expr, scope).map_err(|why| {
                    diagnostic(format!(
                        "Data attributes on snapshot route {route:?}: {why}"
                    ))
                })?;
            if !words.is_empty() {
                let words = words
                    .iter()
                    .map(|word| format!("{word:?}"))
                    .collect::<Vec<_>>();
                return Err(diagnostic(format!(
                    "{} on snapshot route {route:?} must be constant",
                    words.join(", "),
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn omit_native_hatch_props(plan: &mut exact_plan::Plan) {
    use crate::projection::props;
    use exact_kernel_style::PropId;
    use exact_plan::BindingKind;

    if plan.hatches.is_empty() {
        return;
    }
    let mut omitted = Vec::new();
    for node in plan.nodes.iter() {
        let hatch = crate::plan::bindings(plan, &node).find(props::hatch);
        if let Some(hatch) = hatch.filter(|h| {
            crate::plan::literal_string(plan, h.expr)
                .is_some_and(|word| !plan.handles_hatch(word, "web"))
        }) {
            for id in node.bindings.iter() {
                let binding = plan.binding(id);
                if binding.kind == BindingKind::Prop && binding.id == PropId::NativeViewProps as u16
                {
                    omitted.push((id, hatch));
                }
            }
        }
    }
    for (id, hatch) in omitted {
        // Keep binding indices stable for the source map and the other rows on the node.
        plan.bindings.to_mut()[id.0 as usize] = hatch;
    }
}

fn image_refusal(plan: &Plan, site: usize, decorative: Option<bool>) -> Option<Diagnostic> {
    use crate::diagnostic::INPUT;
    use crate::projection::props;
    use exact_kernel_style::PropId::*;

    if let Some(label) = props::binding(plan, site, AccessibilityLabel) {
        let text = crate::plan::literal_string(plan, label.expr)?;
        if !text.is_empty() {
            return text.trim().is_empty().then(|| refusal(
                INPUT,
                "This image alternative contains only whitespace",
                r#"Describe the image or remove the whitespace to write `alt=""` for decoration"#,
            ));
        }
        let conflict = if props::has_prop(plan, site, TabIndex) {
            "tabindex"
        } else if props::direct(plan, site, AccessibilityRole) == Some("img") {
            "role"
        } else if props::hidden(plan, site) == Some(false) {
            "aria-hidden"
        } else {
            return None;
        };
        return Some(refusal(
            INPUT,
            format!("An empty image alternative conflicts with `{conflict}`"),
            format!(
                "Remove `{conflict}` for decoration or describe the image with a nonempty `alt`"
            ),
        ));
    }
    let labelled = props::binding(plan, site, AccessibilityLabelledBy).is_some_and(|b| {
        crate::plan::literal_string(plan, b.expr).is_none_or(|s| !s.trim().is_empty())
    });
    if labelled
        || props::hidden(plan, site) == Some(true)
        || props::artwork::decorative(plan, site, decorative)
    {
        return None;
    }
    Some(refusal(
        INPUT,
        "This image has no text alternative",
        r#"Describe the image with `alt="…"` or mark it as decorative with `alt=""`"#,
    ))
}

pub(crate) fn images(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) {
    let mut images = std::collections::BTreeMap::new();
    for &site in &census.image_sites {
        let decorative = census.decorative_images.get(&site).copied();
        let Some(issue) = image_refusal(plan, site, decorative) else {
            continue;
        };
        let (_, finding) = images
            .entry((map.node(site), issue.message.clone()))
            .or_insert((site, issue));
        for call in map.node_calls(plan, site) {
            let Ok(range) = provenance::span(map, call, app) else {
                continue;
            };
            if !finding.related.iter().any(|r| r.range == range) {
                finding.related.push(exact_diag::Related {
                    range,
                    note: "This call includes the image".into(),
                });
            }
        }
    }
    for (site, finding) in images.into_values() {
        census.record_refusal(format!("node:{site}"), finding);
    }
}

fn authored_nodes(
    plan: &Plan,
    manifest: &serde_json::Value,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) {
    use crate::projection::props;
    let mut unnamed = std::collections::BTreeSet::new();
    for (site, node) in plan.view_nodes() {
        if node.node_type == exact_kernel_style::NodeType::Image as u8 {
            census.image_sites.push(site);
        }
        if props::dialog(plan, &node)
            && !props::dialog_named(plan, site)
            && map
                .node(site)
                .is_none_or(|location| unnamed.insert(location))
        {
            census.record_refusal(
                format!("node:{site}"),
                refusal(
                    crate::diagnostic::INPUT,
                    "This dialog has no accessible name. A heading alone does not name the dialog.",
                    r#"Give the heading id="dialog-title" and the dialog aria-labelledby="dialog-title", or set aria-label on the dialog"#,
                ),
            );
        }
        for binding in crate::plan::bindings(plan, &node).filter(props::hatch) {
            let word = crate::plan::literal_string(plan, binding.expr);
            let (message, fix) = match word {
                Some(word) if plan.handles_hatch(word, "web") => {
                    let hosts = manifest["hatches"]
                        .get(word)
                        .and_then(serde_json::Value::as_array)
                        .map(|rows| {
                            rows.iter()
                                .filter_map(serde_json::Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_else(|| "all app hosts, including web".into());
                    (
                        format!("Hatch {word:?} declares adapters for {hosts}; the static web publisher has no web adapter"),
                        "Remove web from this hatch's manifest hosts to publish the authored element, or use a web host with its adapter",
                    )
                }
                Some(_) => continue,
                None => (
                    "A hatch needs its literal manifest word".into(),
                    "Use a manifest hatch word as a literal",
                ),
            };
            let mut diagnostic = refusal(STATIC, message, fix);
            diagnostic.range = provenance::range(map, site, app).ok();
            census.record_refusal(format!("node:{site}"), diagnostic);
        }
    }
}

pub(crate) fn admit(
    plan: &Plan,
    manifest: &serde_json::Value,
    map: &contract::SourceMap,
    app: &Path,
    snapshot: bool,
    turn_candidate: bool,
    census: &mut crate::census::Census,
) -> Result<(), Box<Diagnostic>> {
    if let Some(input) = plan
        .visit_inputs
        .iter()
        .find(|input| !input.initial_only)
        .or_else(|| plan.visit_inputs.first())
    {
        let name = plan.str(plan.resource(input.resource).name);
        let shown = |n: &str| n.split('#').next().unwrap().to_owned();
        let mut d = unsupported(
            format!("The web cannot read visit state `{}` in route resource `{}`.", shown(plan.str(plan.slot(input.slot).name)), shown(name)),
            "For server-side search, pass a query parameter on submit. For loaded rows, use a local `filter`.",
        );
        d.range = provenance::declared(map, name, app)
            .map_err(input_error("Check the resource declaration"))?;
        return Err(d);
    }
    authored_nodes(plan, manifest, map, app, census);
    crate::projection::styles::control_paint(plan, census)
        .map_err(|(site, why)| reject(&why, Some(Source::Node(site)), map, app))?;
    if let Err((name, why)) =
        crate::resource::sources::viewport_admit(plan, census.fragment.is_some())
    {
        let mut diagnostic = reject(&why, Some(Source::Declaration(plan.str(name))), map, app);
        diagnostic.message = why;
        return Err(diagnostic.into());
    }
    let live = crate::resource::live(plan, snapshot);
    if !live && (snapshot || !turn_candidate) {
        admit_static(plan, map, app, census)?;
    }
    let unsupported_surface = plan.view_nodes().find_map(|(id, n)| {
        (n.surface.is_some()
            && ((snapshot || census.fragment.is_some())
                || (!plan.facts.drawings.admits(plan, &n) && !plan.facts.worlds.admits(plan, &n))))
        .then_some(id)
    });
    let standalone = !snapshot && census.fragment.is_none() && census.embed.is_none();
    if !standalone && crate::commands::selected(plan).locale {
        return Err(refusal(
            STATIC,
            "setLocale needs a live standalone document",
            "Remove setLocale or publish a standalone page without snapshots",
        )
        .into());
    }
    let mut missing_resource = None;
    let mut delivery = None;
    if live {
        for row in &plan.resources {
            let source = plan.str(row.source);
            if crate::resource::sources::bypasses_request(plan, row)
                || crate::modules::resource(plan, row)
                || plan.fetch_named(source).is_some()
            {
                continue;
            }
            let name = plan.str(row.name);
            if source == exact_plan_analysis::delivery::SOURCE {
                delivery.get_or_insert(name);
                continue;
            }
            missing_resource.get_or_insert(name);
        }
    }
    let requirements = [
        (
            !standalone && crate::commands::selected(plan).root_font,
            "setRootFontSize on a live standalone document",
            None,
        ),
        (
            !standalone && crate::commands::selected(plan).scheme,
            "setScheme on a live standalone document",
            None,
        ),
        (
            missing_resource.is_some(),
            "a resource answer or refresh",
            missing_resource.map(Source::Declaration),
        ),
        (
            clock::requirement(plan, snapshot).is_some(),
            clock::requirement(plan, snapshot).unwrap_or("a timer"),
            None,
        ),
        (!plan.sequences.is_empty(), "a sequence clock", None),
        (
            !plan.module_events.is_empty() && !plan.facts.modules.enabled(),
            "a module event",
            None,
        ),
        (
            unsupported_surface.is_some(),
            "a drawing surface",
            unsupported_surface.map(Source::Node),
        ),
        (
            !plan.faces.is_empty() && (census.fragment.is_some() || census.embed.is_some()),
            "an external font in an embedded document",
            None,
        ),
        (
            !plan.keyframes.is_empty() && census.fragment.is_some(),
            "standalone document scope for CSS keyframes",
            None,
        ),
    ];
    for (needed, requirement, source) in requirements {
        if needed {
            let d = reject(requirement, source, map, app);
            census.record_refusal("plan:requirement", d);
        }
    }
    if let Some(name) = delivery {
        let mut diagnostic = refusal(
            STATIC,
            format!("The web target cannot publish this `exactDelivery()` shape or lifetime for resource `{name}`"),
            format!("Remove `{name}` or use a fixed record with version, buildNumber or production"),
        );
        match provenance::declared(map, name, app) {
            Ok(range) => diagnostic.range = range,
            Err(error) => diagnostic.message.push_str(&format!(". {error}")),
        }
        return Err(diagnostic.into());
    }
    if crate::routes::enabled(plan) && !snapshot {
        crate::routes::admit(plan)
    } else {
        crate::url_inputs::admit(plan, map, app, snapshot)
    }
}

/// A clock tick, live answer, login or language change can update a route without navigation.
pub(crate) fn live(plan: &Plan) -> bool {
    clock::enabled(plan)
        || crate::live_reads::enabled(plan)
        || auth::declared(plan)
        || crate::texts::enabled(plan)
        || crate::commands::selected(plan).locale
}

pub(crate) fn account_sources(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    manifest: &serde_json::Value,
) -> Result<(), Box<Diagnostic>> {
    // Without an account operation the page carries no account runtime and sends no cookie.
    let Some(name) = plan.account_call() else {
        return Ok(());
    };
    if matches!(contract::web_auth(manifest), Ok(Some(_))) {
        // The runtime sets the login generation itself, on requests whose answers it can check
        // (LLP 1172.009 E5).
        if plan.fetches.iter().any(|f| {
            plan.fetch_parts(f.headers)
                .any(|(name, _)| name.eq_ignore_ascii_case("Exact-Login"))
        }) {
            return Err(unsupported(
                "the `Exact-Login` header is reserved: `auth.web` sets it on every request to the account origin",
                "Remove the `Exact-Login` header from the source",
            ));
        }
        if manifest
            .get("event_streams")
            .and_then(serde_json::Value::as_object)
            .is_some_and(|streams| !streams.is_empty())
        {
            return Err(unsupported(
                "`event_streams` cannot confirm `Exact-Login`, which `auth.web` requires of every answer",
                "Remove `event_streams`, or read the same data through a declared HTTP source",
            ));
        }
        return Ok(());
    }
    let range = plan
        .resources
        .iter()
        .find(|r| plan.str(r.source) == name)
        .and_then(|r| {
            provenance::declared(map, plan.str(r.name), app)
                .ok()
                .flatten()
        });
    Err(account_refusal(&format!("`{name}`"), range).into())
}

pub(crate) fn account_refusal(name: &str, range: Option<exact_diag::Range>) -> Diagnostic {
    let mut diagnostic = refusal(
        STATIC,
        format!("{name}: account sign-in is not yet supported on the web target"),
        contract::WEB_FIX,
    );
    diagnostic.range = range;
    diagnostic
}

pub(crate) fn admit_static(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    census: &mut crate::census::Census,
) -> Result<(), Box<Diagnostic>> {
    let routed = plan.router.map(|_| plan.unselected());
    for (site, node) in plan.view_nodes() {
        if plan.facts.route_arms.is_some() && !crate::regions::emitted_node(plan, &node) {
            continue;
        }
        if let Some(probe) = &routed {
            crate::bindings::styles::static_route_lengths(probe, &node, census);
        }
        let active = !node.handlers.is_empty()
            || crate::plan::bindings(plan, &node).any(|b| {
                !crate::projection::props::fixed_markup(plan, &node, &b)
                    && crate::active::reads_state(plan, b.expr)
            });
        if active && plan.repeated(node.arm) && !crate::bindings::dead_length_site(plan, &node) {
            let d = refusal(
                crate::diagnostic::REPEATED,
                format!("Node {site} is an active site inside a repeated region"),
                "Move the active site outside the loop, or add per-instance active lowering",
            )
            .range(provenance::range(map, site, app).map_err(|e| reject(&e, None, map, app))?);
            census.record_refusal(format!("node:{site}"), d);
        }
    }
    if crate::active::changing_regions(plan) {
        let d = reject("mutable region structure", None, map, app);
        census.record_refusal("plan:region", d);
    }
    for resource in &plan.resources {
        if crate::active::resource_inputs(plan, resource)
            .any(|code| crate::active::depends(plan, code))
        {
            let d = reject(
                "a resource with writable inputs",
                Some(Source::Declaration(plan.str(resource.name))),
                map,
                app,
            );
            census.record_refusal("plan:resource", d);
        }
    }
    Ok(())
}

fn reject(
    requirement: &str,
    source: Option<Source<'_>>,
    map: &contract::SourceMap,
    app: &Path,
) -> Diagnostic {
    let (owner, range) = match source {
        Some(Source::Node(node)) => (
            format!("Node {node}"),
            provenance::range(map, node, app).map(Some),
        ),
        Some(Source::Declaration(name)) => (
            format!("Declaration {name}"),
            provenance::declared(map, name, app),
        ),
        None => ("Plan".into(), Ok(None)),
    };
    let mut d = refusal(STATIC, format!("{owner} needs {requirement}"),
        "Remove the named requirement, or build this route with an emitter that supports active regions")
        .expected("A route whose complete state settles at build time")
        .actual(requirement);
    match range {
        Ok(range) => d.range = range,
        Err(e) => d.message.push_str(&format!("; {e}")),
    }
    d
}

#[cfg(test)]
#[path = "../tests/support/hatch-plan.rs"]
mod hatch_plan_tests;

#[cfg(test)]
#[path = "labelled_by_tests.rs"]
mod labelled_by;
