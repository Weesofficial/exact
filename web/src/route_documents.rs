//! Projects each route of a publication to its document. A release build of
//! many routes splits them across threads. Each thread owns a plan and census.
//! Results merge in route order.

use super::*;
use crate::control_emission::pick;
use std::collections::BTreeSet;
use std::ops::Range;

/// What every route of one publication reads.
pub(crate) struct Shared<'a> {
    pub(crate) options: &'a Build,
    pub(crate) map: &'a contract::SourceMap,
    pub(crate) app: &'a Path,
    pub(crate) routes: &'a [(String, String)],
    pub(crate) shells: &'a BTreeSet<String>,
    pub(crate) all_tabs: &'a tab_keys::Selection,
    pub(crate) control_mode_css: &'a BTreeMap<(String, usize), String>,
    pub(crate) viewport_meta: &'a Result<String, Diagnostic>,
    pub(crate) preview_head: &'a str,
    pub(crate) app_head: &'a str,
    pub(crate) fonts: &'a str,
    pub(crate) title: &'a str,
    pub(crate) pointer_local_insets: u32,
    pub(crate) edit_measure: bool,
    pub(crate) client_shell: bool,
    pub(crate) cache_session: bool,
    pub(crate) routed: bool,
    pub(crate) drag: bool,
    pub(crate) literal_mode: bool,
    pub(crate) base_live: bool,
    pub(crate) turn_candidate: bool,
    pub(crate) development_view: bool,
    pub(crate) snapshot_data: bool,
    pub(crate) tx_split: bool,
    pub(crate) release_single_session: bool,
    pub(crate) request_regions: bool,
    pub(crate) literal_regions: bool,
    pub(crate) baked_stack: bool,
    pub(crate) control_paired_paint: bool,
}

/// What projecting routes publishes, merged in route order.
#[derive(Default)]
pub(crate) struct Out {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) statuses: BTreeMap<String, u16>,
    pub(crate) tabs_by_document: BTreeMap<String, tab_keys::Script>,
    pub(crate) document_files: BTreeSet<String>,
    pub(crate) route_records: Vec<native_route::RouteRecord>,
    pub(crate) readonly_sites: BTreeSet<usize>,
    pub(crate) control_needs: BTreeMap<String, control::Needs>,
    pub(crate) elements: BTreeMap<String, exact_diag::Range>,
    pub(crate) region_links: BTreeMap<String, Vec<String>>,
    pub(crate) activations: BTreeMap<String, Range<usize>>,
    pub(crate) region_scripts: BTreeMap<String, regions::Document>,
    pub(crate) long_list_hints: BTreeMap<String, list_hint::Hint>,
    pub(crate) tx_docs: Vec<region_tx::TxDoc>,
    pub(crate) colds: BTreeMap<String, control::ColdControls>,
    /// Nodes selected by at least one independently scripted document.
    pub(crate) local_sites: Vec<bool>,
}

/// What only the sequential projection reads.
pub(crate) struct Alone<'a, 'p> {
    pub(crate) snapshot: Option<&'a snapshot::Snapshot>,
    pub(crate) without_drawing: Option<&'a plan::Plan<'p>>,
    pub(crate) readers: &'a mut markup::row::Readers,
}

// Borrow only the inputs a worker can read across threads. Each invocation
// starts with fresh caches and accumulators.
macro_rules! worker_inputs {
    ($source:ident, $($field:ident),+ $(,)?) => {{
        $(let $field = &$source.$field;)+
        move || Self {
            $($field: $field.clone(),)+
            ..Self::default()
        }
    }};
}
pub(crate) use worker_inputs;

pub(crate) struct Sheets {
    pub(crate) root_css: String,
    layout_css: String,
    /// The rules that no development edit can replace.
    fixed_css: String,
    scheme: Option<&'static str>,
}

pub(crate) fn sheets(
    plan: &plan::Plan,
    census: &mut census::Census,
    page: &projection::Page,
    fonts: &str,
    pointer_local_insets: u32,
    control_paired_paint: bool,
    file: Option<&str>,
) -> Result<Sheets, Box<Diagnostic>> {
    let root_css = if page.root_height {
        projection::styles::ROOT_CHAIN
    } else {
        pick(routes::joined(plan), "html,body{height:100%}")
    };
    let accent =
        crate::tint::sheet(plan, census.fragment.is_some()).map_err(projection::unsupported)?;
    let paint_scheme = page.paired_paint
        || control_paired_paint
        || accent.paired
        || census.edit_scheme != "light dark";
    if let Some(file) = file.filter(|_| paint_scheme && census.edit_scripts.is_some()) {
        census.paired_documents.insert(file.to_owned());
    }
    let scheme = (paint_scheme || !page.grouped_style.is_empty()).then_some(census.edit_scheme);
    let mode_css = census.mode_css.values().cloned().collect::<String>();
    // A page takes an edited accent with its sheet. A fragment has no sheet to edit.
    let fixed_css = format!(
        "{mode_css}{}",
        pick(census.fragment.is_some(), accent.css.as_str())
    );
    if let Some(file) = file.filter(|_| census.edit_scripts.is_some() && !fixed_css.is_empty()) {
        census
            .edit_mode_css
            .insert(file.to_owned(), fixed_css.clone());
    }
    use projection::styles::{html_css, local_insets, HtmlCss};
    let (pointer, _) = census.pointer.sheets();
    let mut layout_css =
        census.layout_defaults.css() + html_css(&mode_css, HtmlCss::StyleElement).as_ref();
    census.css_sheet.apply_doc(
        &mut layout_css,
        page.covered,
        !page.drag_style.is_empty(),
        !census.sites.is_empty(),
        census.paint.is_some(),
    );
    plan.facts.replies.style(&mut layout_css);
    active::events::refresh_style(plan, &mut layout_css);
    for rule in census.control_paint.values() {
        layout_css.push_str(html_css(rule, HtmlCss::StyleElement).as_ref());
    }
    layout_css.push_str(html_css(pointer, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.part_style, HtmlCss::StyleElement).as_ref());
    let whole = census.embed.is_none() && census.fragment.is_none();
    let sheet = routes::split::sheet_selector(plan).filter(|_| whole);
    if let Some(selector) = sheet {
        layout_css.push_str(&routes::split::sheet_style(plan, selector));
    }
    layout_css.push_str(html_css(&page.animation_style, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.grouped_style, HtmlCss::StyleElement).as_ref());
    layout_css.push_str(html_css(&page.drag_style, HtmlCss::StyleElement).as_ref());
    let button_scheme =
        (scheme.is_none() && census.scheme_cookie.is_none()).then_some(census.edit_scheme);
    page.destructive_ink
        .append_css(&mut layout_css, button_scheme);
    let insets = census.local_insets
        | pointer_local_insets
        | projection::styles::reads_local_inset(&page.grouped_style);
    layout_css.push_str(html_css(&accent.css, HtmlCss::StyleElement).as_ref());
    if insets != 0 {
        let selector = census.fragment.as_ref().map_or(":root", |_| ":scope");
        local_insets(&mut layout_css, selector, insets, sheet);
    }
    let cover = page.covered || census.embed.is_some() && routes::joined(plan);
    let route_css = if cover && page.split_style.is_empty() {
        output::covering_css(plan)
    } else {
        &page.split_style
    };
    let ground = &page.ground.css;
    let mut root_css = format!("{root_css}{ground}{layout_css}{route_css}{}", fonts);
    if plan.facts.route_options.slide {
        root_css.extend(include_str!("route-slide.css").lines());
    }
    if let Some(scheme) = scheme {
        output::append_scheme(&mut root_css, scheme);
    }
    Ok(Sheets {
        root_css,
        layout_css,
        fixed_css,
        scheme,
    })
}

pub(crate) fn project(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    docs: &[(String, String)],
    alone: Alone<'_, '_>,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    let options = shared.options;
    let all_tabs = shared.all_tabs;
    let map = shared.map;
    let app = shared.app;
    let Alone {
        snapshot,
        without_drawing,
        readers,
    } = alone;
    let mut development_scripts = BTreeMap::<String, Vec<&str>>::new();
    let mut tab_cache = BTreeMap::new();
    let mut list_hint_cache = list_hint::Cache::default();
    let can_share_url_reader =
        census.data_regions && static_pages::has_static_pages(plan) && !routes::stateful(plan);
    // A local action can require turns on just one side of a route-name guard.
    let local_actions = shared.base_live
        && !shared.routed
        && !options.development
        && plan.router.is_some()
        && !plan.regions.is_empty()
        && active::needs_turns(plan)
        && !resource::ordinary_live(plan)
        && !bindings::lacks_direct_writer(plan);
    let mut last_reader: Option<(String, String)> = None;
    // Parameterized pages share derive values and handler facts by route shape.
    let mut split_facts = std::collections::HashMap::new();
    let mut session_derives = None;
    let timed = || shared.edit_measure.then(edit_timing::start).flatten();
    for (index, (url, file)) in docs.iter().enumerate() {
        OpenStage::Project(index + 1, docs.len()).report(options, census)?;
        census.css_sheet.next_doc();
        census.mode_css.clone_from(shared.control_mode_css);
        let pattern_shell = shared.shells.contains(file) || file == "404.html";
        census.defer_route_links = pattern_shell && census.shared_region_url;
        census.pattern_cover = pattern_shell || !plan.query_params.is_empty() && !url.contains('?');
        census.defer_cover = !shared.routed
            || shared.request_regions && (!shared.baked_stack || census.pattern_cover);
        census.ink_order = "";
        let previous: BTreeSet<_> = census.refusals.keys().cloned().collect();
        let starting = timed();
        // Only the booted view tells us which live styles are mounted. A style
        // in an inactive branch can still leave the page adopting rows by key.
        let ordinals = shared.tx_split && (pattern_shell || url_inputs::needed(plan))
            || shared.base_live && resource::adopts_by_key(plan, options.development)
            || control::submit::repeated(plan);
        let runner = plan.boot_document(url, ordinals);
        crate::finish_edit(
            starting,
            "boot route",
            || json!({"route":url,"nodes":plan.nodes.len()}),
        );
        let projecting = timed();
        let mut share_url_reader = false;
        let (mut page, route_proof, route_draws, own_selection, tx_doc) = runner
            .and_then(|mut runner| {
                if !readers.is_empty() {
                    let bake = markup::row::Bake::prepare(plan, &runner, std::mem::take(readers))
                        .map_err(projection::unsupported)?;
                    census.row_markup = Some(std::rc::Rc::new(bake));
                }
                if let Some(snapshot) = &snapshot {
                    if shared.snapshot_data {
                        admission::snapshot_data(plan, &runner, url, map, app)?;
                    }
                    runner = snapshot.settle(plan, url, census)?;
                    if shared.snapshot_data && options.development {
                        for id in 0..plan.resources.len() {
                            census.record(format!("resource {id}"), "build");
                        }
                    }
                }
                if census.data_regions {
                    census.route_targets.observe(plan, &runner);
                }
                let route_draws = drawing::route_draws(plan, &runner);
                let proof = (!shared.client_shell
                    && shared.routed
                    && options.fragment.is_none()
                    && census.embed.is_none()
                    && (!options.development || all_tabs.script.is_some())
                    && snapshot.is_none()
                    && !window_mode::enabled(plan)
                    && !route_draws)
                    .then(|| native_route::prove(plan, map, app, url, Some(&runner)));
                let native = proof.as_ref().is_some_and(native_route::Proof::is_static);
                census.native = native && !options.development;
                census.mixed |= census.native;
                let independent = census.native || !shared.routed && !options.development;
                let drawless_plan = without_drawing.filter(|_| independent && !route_draws);
                let document_plan = drawless_plan.unwrap_or(plan);
                census.drawings.clone_from(&document_plan.facts.drawings);
                let base_live = drawless_plan.map_or(shared.base_live, |plan| {
                    (shared.drag || resource::live(plan, snapshot.is_some()))
                        && !shared.literal_mode
                });
                let publishes_runtime = !shared.routed
                    || routes::varies(document_plan, url)
                    || resource::sources::platforms(plan)
                    || window_mode::enabled(plan);
                let activates = !census.native && publishes_runtime;
                let grouped = grouped::selected(document_plan);
                let can_change_route = (all_tabs.script.is_some() || grouped)
                    && plan.router.is_some()
                    && !native
                    && publishes_runtime
                    && base_live
                    && (routes::input(plan) || shared.request_regions)
                    && (!shared.request_regions
                        || pattern_shell
                        || regions::continues(plan, &runner).map_err(projection::unsupported)?);
                let route_arms = std::cell::LazyCell::new(|| regions::selection(plan, &runner));
                let tabs = if all_tabs.script.is_some()
                    && plan.router.is_some()
                    && (!can_change_route || shared.tx_split)
                {
                    tab_cache
                        .entry(route_arms.clone())
                        .or_insert_with_key(|arms| tab_keys::select_arms(plan, arms.clone()))
                } else {
                    all_tabs
                };
                // Sibling templates share the first installed listener. A template can install it
                // after this document has loaded.
                let shared_script = if shared.tx_split && activates {
                    all_tabs.script
                } else {
                    tabs.script
                };
                let script = tabs.script.and(shared_script);
                census.authored_tab_keys = tabs.marks(shared_script);
                if let Some(script) = script {
                    out.tabs_by_document.insert(file.clone(), script);
                }
                let mut projection_plan = plan::Plan::for_projection(plan, runner.plan());
                projection_plan.facts.embed_non_doc.set(
                    census
                        .embed
                        .as_ref()
                        .is_some_and(|e| e.history != route_embed::HistoryMode::Document),
                );
                let live_page = shared.development_view || activates && base_live;
                let split = shared.tx_split && activates && base_live;
                let arms = if split || local_actions {
                    Some(route_arms.clone())
                } else {
                    (census.shared_region_url && !out.region_scripts.is_empty())
                        .then(|| regions::own_selection(plan, &runner))
                        .flatten()
                        .or_else(|| {
                            static_pages::live_route_arms(
                                plan,
                                &runner,
                                live_page,
                                options.development,
                            )
                        })
                };
                let own_selection = arms.is_some();
                if own_selection {
                    control::admission::hand(plan, &projection_plan);
                    projection_plan.facts.route_arms = arms;
                    projection_plan.facts.name_guards = plan.facts.name_guards.clone();
                }
                if local_actions {
                    projection_plan.facts.local_actions = true;
                    out.local_sites.resize(plan.nodes.len(), false);
                    for (seen, node) in out.local_sites.iter_mut().zip(plan.nodes.iter()) {
                        *seen = *seen || regions::emitted_node(&projection_plan, &node);
                    }
                }
                projection_plan.facts.release_single_session =
                    shared.release_single_session || split;
                let mut tx_doc = None;
                if split {
                    projection_plan.facts.tx_split = true;
                    projection_plan.facts.variable_address = shared.shells.contains(file)
                        || crate::url_inputs::in_view(&projection_plan);
                    let arms = &*route_arms;
                    let (derives, has_reactive_each, has_cold_handlers) =
                        split_facts.get(arms).cloned().unwrap_or_else(|| {
                            let facts = (
                                region_tx::constant_derives(&projection_plan, &runner),
                                tx_opt::has_reactive_each(&projection_plan),
                                tx_opt::has_cold_interactive_handlers(&projection_plan),
                            );
                            split_facts.insert(arms.clone(), facts.clone());
                            facts
                        });
                    projection_plan.facts.tx_constant_derives = derives;
                    tx_doc = plan
                        .route_pattern(url)
                        .or_else(|| plan.route_index().fallback())
                        .map(|index| region_tx::TxDoc {
                            url: url.clone(),
                            file: file.clone(),
                            route_name: plan.str(plan.routes[index].name).to_owned(),
                            has_inline_tabs: out.tabs_by_document.contains_key(file),
                            has_reactive_each,
                            has_cold_handlers,
                        });
                } else if shared.release_single_session && activates && base_live {
                    projection_plan.facts.tx_constant_derives = session_derives
                        .get_or_insert_with(|| region_tx::constant_derives(plan, &runner))
                        .clone();
                }
                // A shared reader cannot rely on a document's class names.
                // Emit inline styles in both the initial markup and its patches.
                share_url_reader = can_share_url_reader && live_page;
                let classes = census.css_sheet.enabled;
                census.css_sheet.enabled &= !share_url_reader;
                let mut page = projection::project_plan(
                    projection_plan,
                    &runner,
                    Some((map, app)),
                    shared.routes,
                    census,
                    (
                        live_page && !local_actions,
                        shared.turn_candidate
                            && (shared.development_view || activates && snapshot.is_none()),
                    ),
                )?;
                census.css_sheet.enabled = classes;
                if census.shared_region_url && pattern_shell && page.activation_view.is_some() {
                    page.region_draft = Some(
                        regions::Draft::settled(plan, &runner).map_err(projection::unsupported)?,
                    );
                }
                if grouped {
                    let writes_router = (options.development || activates && base_live)
                        && document_plan
                            .router
                            .is_some_and(|id| active::writable(document_plan).contains(&id.0));
                    // The development surface can open any declared route in place.
                    let development_open = options.development && document_plan.router.is_some();
                    page.grouped_style = grouped::document_sheet(
                        document_plan,
                        &runner,
                        can_change_route || writes_router || development_open,
                    );
                }
                if !options.development && options.fragment.is_none() {
                    list_hint::collect_cached(
                        plan,
                        &route_arms,
                        map,
                        app,
                        file,
                        &mut list_hint_cache,
                        &mut out.long_list_hints,
                    );
                }
                Ok((page, proof, route_draws, own_selection, tx_doc))
            })
            .map_err(|mut d| {
                if file == "404.html" {
                    d.message = format!("Authored notfound route: {}", d.message);
                }
                d
            })?;
        crate::finish_edit(projecting, "project route", || {
            json!({
                "route":url,"scratch_html":page.html.len(),"ranges":page.elements.len(),
                "sites":census.sites.len(),"style_records":census.styles.len()
            })
        });
        let comparing = timed();
        if file == "404.html" {
            for (key, d) in &mut census.refusals {
                if !previous.contains(key) {
                    d.message = format!("Authored notfound route: {}", d.message);
                }
            }
        }
        if let Some(status) = page.head.status {
            out.statuses.insert(file.clone(), status);
        }
        let viewport = if page.viewport_activation {
            resource::sources::paint_guard(
                census.fragment.is_none(),
                page.viewport_reads
                    .as_ref()
                    .unwrap_or_else(|| plan.viewport_reads()),
                page.autofocus,
            )
            .map_err(|why| diagnostic::unsupported(why, "Preserve the platform activation guard"))?
        } else {
            String::new()
        };
        page.host_head.push_str(shared.preview_head);
        shared.app_head.clone_into(&mut page.app_head);
        let viewport_meta = shared.viewport_meta.as_ref().map_err(Clone::clone)?;
        if let Some(scripts) = &mut census.edit_scripts {
            scripts.route(
                file,
                [
                    &viewport,
                    viewport_meta,
                    &page.request_head.html,
                    &page.ground.script,
                    &page.shape_data,
                    page.edit_activation.as_deref().unwrap_or(&page.activation),
                ],
                out.tabs_by_document.get(file).copied(),
            );
        }
        let Sheets {
            root_css,
            layout_css,
            fixed_css,
            scheme,
        } = sheets(
            plan,
            census,
            &page,
            shared.fonts,
            shared.pointer_local_insets,
            shared.control_paired_paint,
            Some(file),
        )?;
        let (_, sizes) = census.pointer.sheets();
        let editable_sheet = census.edit_scripts.is_some() && options.fragment.is_none();
        if editable_sheet {
            census.edit_sheets.insert(file.clone(), root_css.clone());
        }
        if census.edit_only {
            crate::finish_edit(
                comparing,
                "collect script parts and viewport policy",
                || json!({"route":url}),
            );
            continue;
        }
        // A live picker paints the base table while the saved choice loads.
        // A scriptless sibling keeps the language declared for its static text.
        let picker = !page.activation.is_empty() && commands::selected(plan).locale;
        let lang = texts::document(plan, census.lang.as_deref().filter(|_| !picker));
        // Group the finished scripts. Control hooks and launch code can differ by route.
        if census.defer_activation() {
            development_scripts
                .entry(std::mem::take(&mut page.activation))
                .or_default()
                .push(file);
        }
        if !viewport.is_empty() {
            page.html.insert_str(0, &viewport);
        }
        // A live URL read includes the entire slug list. Share it before retaining
        // the documents so neither memory nor published bytes grow quadratically.
        if share_url_reader && !page.activation.is_empty() {
            if last_reader
                .as_ref()
                .is_none_or(|(js, _)| js != &page.activation)
            {
                last_reader = output::session_asset(&page.activation).map(|(path, tag, script)| {
                    out.files.entry(path).or_insert_with(|| script.to_vec());
                    (page.activation.clone(), tag)
                });
            }
            if let Some((_, tag)) = &last_reader {
                page.html.truncate(page.html.len() - page.activation.len());
                page.html.push_str(tag);
                page.activation.clone_from(tag);
            }
        }
        let html = if let Some(embed) = &census.embed {
            embed_build::bundle_module(plan, &page, &root_css, embed, census.app_id.as_deref())
                .map_err(projection::unsupported)?
        } else if let Some(root) = &options.fragment {
            embed_build::fragment_document(root, scheme, &fixed_css, &layout_css, &page.html)
        } else {
            if page.boot.split.is_some() || page.boot.cold {
                page.boot.cold &= viewport.is_empty();
                page.boot.launch = page.request_head.external;
                census.boots.insert(file.clone(), page.boot);
            }
            output::open_document(
                shared.title,
                lang,
                &page,
                (census.ink_order, &root_css, sizes),
                viewport_meta,
                editable_sheet,
            )
        };

        if !options.development && options.fragment.is_none() && snapshot.is_none() {
            out.route_records.push(native_route::RouteRecord::new(
                url.clone(),
                file.clone(),
                route_proof,
                route_draws,
                window_mode::enabled(plan),
                &page,
                !viewport.is_empty(),
            ));
        }
        if page
            .control_hooks
            .as_ref()
            .is_some_and(|h| h.event_dispatch().is_some())
        {
            out.readonly_sites
                .extend(page.control_needs.readonly_sites());
        }
        if page.control_needs.early_input.is_some() || !page.control_needs.union.is_empty() {
            out.control_needs.insert(file.clone(), page.control_needs);
        }
        for (path, range) in page.elements {
            out.elements.insert(format!("{url}#{path}"), range);
        }
        if !page.region_links.is_empty() {
            out.region_links.insert(file.clone(), page.region_links);
        }
        if (page.activation_module || shared.cache_session) && !page.activation.is_empty() {
            out.activations
                .insert(file.clone(), html.len() - page.activation.len()..html.len());
            if page.activation_module {
                page.cold.deferred_media = page.cold.media && page.boot.startup.is_some();
                out.colds.insert(file.clone(), page.cold);
            }
        }
        if census.split_regions {
            if let Some(view) = page.activation_view {
                out.region_scripts.insert(
                    file.clone(),
                    regions::Document {
                        cold: page.cold,
                        rebind_controls: page.rebind_controls,
                        stamp_keys: page.stamp_keys,
                        window_baked: page.window_baked,
                        activation: html.len() - page.activation.len()..html.len(),
                        shape_bytes: if shared.literal_regions {
                            page.shape_data.len()
                        } else {
                            0
                        },
                        view,
                        edits: page.region_edits,
                        sites: page.region_sites,
                        covered: page.covered,
                        pattern_shell,
                        deferred_href: page.deferred_href,
                        draft: page.region_draft,
                        own_selection,
                        early_controls: page
                            .control_hooks
                            .as_ref()
                            .is_some_and(|hooks| hooks.activates_early()),
                    },
                );
            }
        }
        if page.boot.split.is_some() {
            out.tx_docs.extend(tx_doc);
        }
        if census.embed.is_none() {
            out.document_files.insert(file.clone());
        }
        out.files.insert(file.clone(), html.into_bytes());
    }
    if let Some(inspector) = census.inspector.take() {
        inspector.publish(
            &mut out.files,
            development_scripts,
            plan.facts.replies.enabled(),
        );
    }
    Ok(())
}

/// When early media events prevent a route from sharing one script, try logging edits on
/// every page of the route. If the scripts still differ, inline scripts run before managed
/// frames load, so pages with frames can omit the recorder for them.
pub(crate) fn project_again(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    snapshot: Option<&snapshot::Snapshot>,
    without_drawing: Option<&plan::Plan<'_>>,
    files: &mut BTreeMap<String, Vec<u8>>,
    activations: &mut BTreeMap<String, Range<usize>>,
) -> Result<(), Box<Diagnostic>> {
    if !census.cold_documents.values().any(|cold| cold.media) {
        return Ok(());
    }
    let mut routes = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
    for (url, file) in shared.routes {
        let Some(cold) = census.cold_documents.get(file) else {
            continue;
        };
        let route = plan.route_pattern(url);
        let route = route.or_else(|| plan.route_index().fallback());
        let (docs, colds) = routes.entry(route).or_default();
        docs.push((url.clone(), file.clone()));
        colds.push(*cold);
    }
    for (docs, colds) in routes.into_values() {
        let agree = |files: &BTreeMap<_, Vec<u8>>, activations: &BTreeMap<_, Range<usize>>| {
            let mut scripts = docs.iter().map(|(_, file)| {
                let range = activations.get(file)?;
                Some(&files[file][range.clone()])
            });
            let first = scripts.next().flatten();
            scripts.all(|script| script == first)
        };
        let log = |cold: &control::ColdControls| (cold.actions(), cold.choice_reader);
        // A press or a submit keeps a log of its own, which the other documents would not have.
        let logged = colds.iter().any(|cold| cold.actions())
            && !colds.iter().any(|cold| cold.press || cold.submit)
            && !colds.windows(2).all(|pair| log(&pair[0]) == log(&pair[1]));
        let choices = colds.iter().any(|cold| cold.choice_reader);
        let frames = colds.iter().any(|cold| cold.frames);
        for (logged, wanted) in [(true, logged), (false, frames)] {
            if !wanted || agree(files, activations) {
                continue;
            }
            census.shared_log = logged.then_some(choices);
            census.own_scripts = !logged;
            census.css_sheet.resume();
            let alone = Alone {
                snapshot,
                without_drawing,
                readers: &mut Default::default(),
            };
            let mut out = Out::default();
            project(shared, plan, census, &docs, alone, &mut out)?;
            census.css_sheet.finalize_files(
                &out.document_files,
                &mut out.files,
                &mut out.region_scripts,
                &mut out.activations,
                &mut census.boots,
            );
            if agree(&out.files, &out.activations) == logged {
                files.extend(out.files);
                activations.extend(out.activations);
                census.cold_documents.extend(out.colds);
            }
        }
    }
    census.shared_log = None;
    census.own_scripts = false;
    Ok(())
}

/// Only independent release documents can run on different threads.
pub(crate) fn threads(
    plan: &plan::Plan<'_>,
    census: &census::Census,
    shared: &Shared<'_>,
    readers_empty: bool,
    snapshot: bool,
) -> usize {
    // The seeds that rebuild routing state count it in the publication's own cells.
    #[cfg(test)]
    if census.publication_work.rebuild_router
        || census.publication_work.rebuild_evaluation_router
        || census.publication_work.rebuild_location_table
        || census.publication_work.rebuild_view_index
        || census.scan_route_patterns
        || census.omit.is_some()
    {
        return 1;
    }
    let sequential = shared.routes.len() < 16
        || shared.edit_measure
        || shared.options.development
        || shared.options.fragment.is_some()
        || census.embed.is_some()
        || snapshot
        || !readers_empty
        || census.edit_scripts.is_some()
        || census.paint.is_some()
        || census.shadow_edit.is_some()
        || census.shared_region_url
        || census.data_regions
        || plan.facts.drawings.enabled()
        || shared.viewport_meta.is_err();
    if sequential {
        return 1;
    }
    let available = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    #[cfg(test)]
    let available = census
        .publication_work
        .available_threads
        .unwrap_or(available);
    available.min(8).min(shared.routes.len() / 4)
}

/// The stack of a projection thread: Rust's 2 MiB default, or more when `RUST_MIN_STACK`
/// asks for more. A smaller request is not honoured, so the nesting a publication
/// reaches does not depend on the environment (LLP 1223.001 D1).
fn projection_stack() -> usize {
    let asked = std::env::var("RUST_MIN_STACK").ok();
    let asked = asked.and_then(|bytes| bytes.parse().ok());
    asked.unwrap_or(0).max(2 << 20)
}

/// Projects the routes on `threads` threads, each over a contiguous run of routes.
pub(crate) fn project_parallel(
    shared: &Shared<'_>,
    plan: &plan::Plan<'_>,
    census: &mut census::Census,
    threads: usize,
    out: &mut Out,
) -> Result<(), Box<Diagnostic>> {
    let facts = plan.facts.worker();
    let worker_census = census.worker();
    let raw: &exact_plan::Plan = plan;
    let routing = plan.shared_routing();
    let checked_locations = plan
        .locations
        .expect("a publication plan checks its locations")
        .checked(plan);
    #[cfg(all(test, debug_assertions))]
    let work = &census.publication_work.routing;
    let chunk = shared.routes.len().div_ceil(threads);
    let stack = projection_stack();
    let results = std::thread::scope(|scope| {
        let handles = shared
            .routes
            .chunks(chunk)
            .enumerate()
            .map(|(thread, docs)| {
                let (routing, checked_locations) = (&routing, &checked_locations);
                let worker = std::thread::Builder::new().stack_size(stack);
                let run = move || {
                    let mut plan = plan::Plan::with_facts(raw, facts());
                    #[cfg(all(test, debug_assertions))]
                    if let Some(work) = work {
                        plan.facts.publication_work = std::rc::Rc::new(census::PublicationWork {
                            routing: Some(work.clone()),
                            ..Default::default()
                        });
                    }
                    let router_cache = routing.router_cache();
                    plan.router_cache = Some(&router_cache);
                    plan.facts.snapshot_index = routing.index();
                    let locations = routes::CheckedLocations::checked(checked_locations.clone());
                    plan.locations = Some(&locations);
                    let mut census = worker_census(thread);
                    #[cfg(test)]
                    {
                        census.publication_work = plan.facts.publication_work.clone();
                    }
                    let alone = Alone {
                        snapshot: None,
                        without_drawing: None,
                        readers: &mut Default::default(),
                    };
                    let mut part = Out::default();
                    project(shared, &plan, &mut census, docs, alone, &mut part)?;
                    Ok((part, census.into_worker_delta()))
                };
                let handle = worker.spawn_scoped(scope, run);
                handle.expect("a route projection thread starts")
            })
            .collect::<Vec<_>>();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("a route projection thread panicked"))
            .collect::<Vec<Result<_, Box<Diagnostic>>>>()
    });
    for (index, result) in results.into_iter().enumerate() {
        let (part, delta) = result?;
        census.merge_worker(delta, index * chunk);
        out.merge(part);
    }
    Ok(())
}

impl Out {
    fn merge(&mut self, part: Self) {
        self.files.extend(part.files);
        self.statuses.extend(part.statuses);
        self.tabs_by_document.extend(part.tabs_by_document);
        self.document_files.extend(part.document_files);
        self.route_records.extend(part.route_records);
        self.readonly_sites.extend(part.readonly_sites);
        self.control_needs.extend(part.control_needs);
        self.elements.extend(part.elements);
        self.region_links.extend(part.region_links);
        self.activations.extend(part.activations);
        self.region_scripts.extend(part.region_scripts);
        self.long_list_hints.extend(part.long_list_hints);
        self.tx_docs.extend(part.tx_docs);
        self.colds.extend(part.colds);
        self.local_sites.resize(part.local_sites.len(), false);
        for (seen, selected) in self.local_sites.iter_mut().zip(part.local_sites) {
            *seen |= selected;
        }
    }
}
