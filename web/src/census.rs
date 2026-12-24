use crate::plan::Plan;
use crate::{
    active,
    diagnostic::{refusal, STATIC},
};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(all(test, debug_assertions))]
pub(crate) use crate::census_tests::RouterWork;
#[cfg(test)]
pub(crate) use crate::census_tests::{record_visit, PublicationWork};

type ActionSite = (exact_plan::ActionsId, Option<usize>);

#[derive(Default)]
pub(crate) struct Census {
    pub(crate) prepare_requests: bool,
    /// Optional session-owned compiler context (for overlays & Layer 1 incremental cache, `LLP 1243.003`).
    pub(crate) compile_session: Option<contract::CompileSession>,
    pub(crate) additional_refusals: Vec<exact_diag::Diagnostic>,
    pub(crate) agent_manifest: bool,
    pub(crate) test_hooks: bool,
    pub(crate) drawings: crate::drawing::Drawings,
    pub(crate) worlds: crate::world::Worlds,
    pub(crate) tooltips: contract::TooltipSettings,
    pub(crate) shortcuts: Option<crate::shortcuts::Policy>,
    pub(crate) modules: crate::modules::Modules,
    pub(crate) motion: crate::motion::Motion,
    pub(crate) media: crate::media::Media,
    pub(crate) length_stops: crate::bindings::stops::Stops,
    pub(crate) authored_tab_keys: BTreeSet<u32>,
    pub(crate) frame_sizing: crate::preview::FrameSizing,
    pub control_paint: BTreeMap<usize, String>,
    /// The rules that the current page's script added to `control_paint`, in order.
    pub(crate) press_rules: Vec<(usize, String)>,
    pub layout_defaults: crate::projection::styles::LayoutDefaults,
    pub editable_button_layout: bool,
    pub input: bool,
    pub(crate) shared_buttons: BTreeSet<usize>,
    pub(crate) view_functions: crate::shapes::ViewFunctions,
    pub(crate) emitted_component_defs: BTreeSet<u32>,
    pub(crate) member_tables: Option<String>,
    pub(crate) literal_regions: bool,
    pub(crate) region_view_code: String,
    pub(crate) row_markup: Option<std::rc::Rc<crate::markup::row::Bake>>,
    pub(crate) row_tables: BTreeSet<u32>,
    pub events_multiple: bool,
    pub(crate) list_windows: crate::list_window::Selection,
    pub(crate) activation_cache:
        Option<std::sync::Arc<crate::activation_cache::SharedActivationCache>>,
    pub regions: Option<serde_json::Value>,
    pub split_regions: bool,
    pub(crate) tx_split: bool,
    pub(crate) sdui_document: bool,
    /// Every document's activation runs as a route module its inline boot opens
    /// (LLP 1191 D2.3, the data split).
    pub(crate) data_regions: bool,
    /// A split client shell shares the opening URL reader with its activation.
    pub(crate) shell_codec: Option<String>,
    /// A route module hands the loader a continuation after preparing its first view.
    pub(crate) cooperative_boot: bool,
    /// What the early input and media events of each document of a data split need.
    pub(crate) cold_documents: BTreeMap<String, crate::control::ColdControls>,
    /// The documents being projected all keep a log, and whether it has the edits of a choice.
    pub(crate) shared_log: Option<bool>,
    /// The documents being projected keep their scripts, although others share modules.
    pub(crate) own_scripts: bool,
    pub(crate) route_targets: crate::regions::RouteTargets,
    /// The region that emitted each (test, arm function) pair.
    pub(crate) route_selectors: BTreeMap<(String, String), usize>,
    pub(crate) shared_region_url: bool,
    pub(crate) region_template: bool,
    pub(crate) defer_art: bool,
    #[cfg(test)]
    pub(crate) publication_work: std::rc::Rc<PublicationWork>,
    #[cfg(test)]
    pub(crate) scan_route_patterns: bool,
    pub(crate) defer_route_links: bool,
    pub(crate) deferred_route_hrefs: BTreeSet<exact_plan::NodesId>,
    pub route_launch: bool,
    pub boots: BTreeMap<String, crate::tx_lazy::Boot>,
    pub defer_cover: bool,
    pub pattern_cover: bool,
    pub development: bool,
    pub(crate) session_selection: bool,
    pub emitted_live: bool,
    pub local_turn: bool,
    pub(crate) image_sites: Vec<usize>,
    pub(crate) decorative_images: BTreeMap<usize, bool>,
    pub(crate) unmapped_images: BTreeSet<(String, usize)>,
    pub refusals: BTreeMap<(String, String, Option<ActionSite>), exact_diag::Diagnostic>,
    pub native: bool,
    pub fragment_mode: Option<String>,
    pub title: String,
    pub app_id: Option<String>,
    /// The document language app.json names.
    pub(crate) lang: Option<String>,
    pub(crate) mounted_refs: bool,
    pub(crate) settings: Option<crate::web_persist::Settings>,
    /// The manifest's `auth.web`, with its issuer, for a page with web sign-in (`auth.rs`).
    pub(crate) web_auth: Option<contract::WebAuth>,
    pub webpage_origin: Option<String>,
    pub scheme_cookie: Option<crate::commands::SchemeCookie>,
    pub sites: Vec<serde_json::Value>,
    pub selections: Option<crate::provenance::Selections>,
    pub inspector: Option<crate::mutation::Inspector>,
    pub inspector_documents: usize,
    pub styles: BTreeMap<usize, String>,
    pub root_height: bool,
    pub local_insets: u32,
    pub paired_paint: bool,
    pub(crate) unreachable_destructive: BTreeSet<exact_plan::NodesId>,
    pub mounted_shadows: BTreeSet<usize>,
    pub literal_window: Option<u32>,
    pub(crate) pointer: crate::viewport_pointer::Sheet,
    pub(crate) css_sheet: crate::css_sheet::Sheet,
    pub(crate) css_sheet_used: Option<BTreeSet<usize>>,
    /// The canvas observer reads this root's inline paint on initial and live rows.
    pub(crate) inline_ground: Option<exact_plan::NodesId>,
    pub mode_css: BTreeMap<(String, usize), String>,
    pub ink_order: &'static str,
    pub mode_children: bool,
    pub fragment: Option<String>,
    pub embed: Option<crate::route_embed::EmbedBuild>,
    pub edit_mode_css: BTreeMap<String, String>,
    pub edit_sheets: BTreeMap<String, String>,
    pub paired_documents: BTreeSet<String>,
    pub edit_scheme: &'static str,
    pub edit_only: bool,
    pub keep_omitted_style_reader: bool,
    pub edit_environment: String,
    pub shadow_edit: Option<ShadowEdit>,
    pub paint: Option<crate::paint_edit::Preparation>,
    pub edit_scripts: Option<crate::tokens::EditScripts>,
    pub asset_cache: Option<std::sync::Arc<crate::assets::Cache>>,
    pub app_bundle: Option<exact_js_ts_build::AppBundleCache>,
    #[cfg(test)]
    pub asset_work: (usize, usize),
    /// Some documents of this publication are static and others live, so an item may be markup in one and script in another.
    pub mixed: bool,
    expected: BTreeSet<String>,
    pub emitted_handlers: usize,
    pub emitted: BTreeMap<String, BTreeSet<&'static str>>,
    /// The handler records of the document being projected; `emitted` holds every document's.
    pub document_handlers: BTreeMap<String, BTreeSet<&'static str>>,
    #[cfg(test)]
    pub omit: Option<String>,
    #[cfg(test)]
    pub first_expression_refusal: bool,
    #[cfg(test)]
    pub omitted_records: usize,
    #[cfg(test)]
    pub seed_release_omissions: bool,
    #[cfg(test)]
    pub route_cases: Vec<(String, String)>,
}

/// `Send` accumulated output of one parallel worker's `Census`.
pub(crate) struct WorkerCensusDelta {
    boots: BTreeMap<String, crate::tx_lazy::Boot>,
    css_sheet: crate::css_sheet::Sheet,
    mixed: bool,
    emitted_live: bool,
    local_turn: bool,
    input: bool,
    events_multiple: bool,
    mode_children: bool,
    editable_button_layout: bool,
    emitted_handlers: usize,
    route_selectors: BTreeMap<(String, String), usize>,
    decorative_images: BTreeMap<usize, bool>,
    unmapped_images: BTreeSet<(String, usize)>,
    refusals: BTreeMap<(String, String, Option<ActionSite>), exact_diag::Diagnostic>,
    emitted: BTreeMap<String, BTreeSet<&'static str>>,
    row_tables: BTreeSet<u32>,
    #[cfg(test)]
    thread: std::thread::ThreadId,
    #[cfg(test)]
    row_label_scans: usize,
    #[cfg(test)]
    native_route_invariants: usize,
}

#[derive(Default)]
pub(crate) struct ShadowEdit {
    pub used: bool,
    pub alternatives: BTreeMap<u32, String>,
}

impl Census {
    pub(crate) fn region_view(&self) -> Self {
        Self {
            length_stops: self.length_stops.clone(),
            row_markup: self.row_markup.clone(),
            scheme_cookie: self.scheme_cookie.clone(),
            lang: self.lang.clone(),
            control_paint: self.control_paint.clone(),
            frame_sizing: self.frame_sizing.clone(),
            pointer: self.pointer.clone(),
            sdui_document: self.sdui_document,
            #[cfg(test)]
            publication_work: self.publication_work.clone(),
            ..Self::default()
        }
    }

    pub(crate) fn region_template(&self) -> Self {
        Self {
            region_template: true,
            mixed: true,
            ..self.region_view()
        }
    }

    pub(crate) fn defer_activation(&self) -> bool {
        self.inspector_documents > 1 && self.inspector.is_some()
    }

    pub(crate) fn read_settings(
        &mut self,
        manifest: &serde_json::Value,
        plan: &Plan,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        use crate::{diagnostic::input_error, shortcuts, web_persist};
        self.mounted_refs = manifest["web_mounted_references"] == true;
        self.settings = web_persist::Settings::read(manifest, plan).map_err(input_error(
            "Declare root persisted states in web_settings.slots in app.json",
        ))?;
        self.tooltips = contract::TooltipSettings::from_manifest(manifest)
            .map_err(input_error("Check the web_tooltips settings in app.json"))?;
        self.shortcuts = shortcuts::read(manifest, plan).map_err(input_error(
            "Declare web_shortcuts with optional in_editors and repeat chord lists",
        ))?;
        Ok(())
    }

    pub(crate) fn has_omitted_styles(&self) -> bool {
        self.sites
            .iter()
            .any(|site| site["origins"].get("omitted").is_some())
    }

    pub(crate) fn uses_omitted_style_reader(&self) -> bool {
        self.keep_omitted_style_reader || self.has_omitted_styles()
    }

    pub(crate) fn worker(&self) -> impl Fn(usize) -> Self + Copy + Send + '_ {
        let inputs = crate::route_documents::worker_inputs!(
            self,
            agent_manifest,
            test_hooks,
            worlds,
            tooltips,
            shortcuts,
            modules,
            motion,
            media,
            length_stops,
            frame_sizing,
            control_paint,
            literal_regions,
            split_regions,
            tx_split,
            sdui_document,
            data_regions,
            shared_region_url,
            deferred_route_hrefs,
            route_launch,
            development,
            session_selection,
            title,
            lang,
            app_id,
            mounted_refs,
            settings,
            web_auth,
            webpage_origin,
            scheme_cookie,
            pointer,
            edit_scheme,
            mixed,
        );
        let sheet = &self.css_sheet;
        let shared_cache = self.activation_cache.as_ref();
        move |thread| {
            let mut local = inputs();
            local.css_sheet = sheet.for_thread(thread);
            local.activation_cache = shared_cache.cloned();
            local
        }
    }

    /// Extract the `Send` accumulated delta produced by a worker `Census`.
    pub(crate) fn into_worker_delta(self) -> WorkerCensusDelta {
        WorkerCensusDelta {
            boots: self.boots,
            css_sheet: self.css_sheet,
            mixed: self.mixed,
            emitted_live: self.emitted_live,
            local_turn: self.local_turn,
            input: self.input,
            events_multiple: self.events_multiple,
            mode_children: self.mode_children,
            editable_button_layout: self.editable_button_layout,
            emitted_handlers: self.emitted_handlers,
            route_selectors: self.route_selectors,
            decorative_images: self.decorative_images,
            unmapped_images: self.unmapped_images,
            refusals: self.refusals,
            emitted: self.emitted,
            row_tables: self.row_tables,
            #[cfg(test)]
            thread: std::thread::current().id(),
            #[cfg(test)]
            row_label_scans: self.publication_work.row_label_scans.get(),
            #[cfg(test)]
            native_route_invariants: self.publication_work.native_route_invariants.get(),
        }
    }

    /// Merge a completed worker delta back into the publication `Census` in route order.
    pub(crate) fn merge_worker(&mut self, other: WorkerCensusDelta, offset: usize) {
        self.boots.extend(other.boots);
        self.css_sheet.merge(other.css_sheet, offset);
        self.mixed |= other.mixed;
        self.emitted_live |= other.emitted_live;
        self.local_turn |= other.local_turn;
        self.input |= other.input;
        self.events_multiple |= other.events_multiple;
        self.mode_children |= other.mode_children;
        self.editable_button_layout |= other.editable_button_layout;
        self.emitted_handlers += other.emitted_handlers;
        self.route_selectors.extend(other.route_selectors);
        self.unmapped_images.extend(other.unmapped_images);
        for (site, hidden) in other.decorative_images {
            self.record_image(site, hidden);
        }
        for (k, d) in other.refusals {
            self.refusals.entry(k).or_insert(d);
        }
        for (k, classes) in other.emitted {
            self.emitted.entry(k).or_default().extend(classes);
        }
        self.row_tables.extend(other.row_tables);
        #[cfg(test)]
        {
            let work = &self.publication_work;
            work.projection_threads.borrow_mut().insert(other.thread);
            work.native_route_invariants
                .update(|n| n + other.native_route_invariants);
            work.row_label_scans.update(|n| n + other.row_label_scans);
        }
    }

    pub fn design() -> Self {
        Self {
            edit_only: true,
            shadow_edit: Some(ShadowEdit::default()),
            edit_scripts: Some(Default::default()),
            ..Self::default()
        }
    }

    // Every instance across rows and documents must be a hidden symbol.
    pub(crate) fn record_image(&mut self, site: usize, decorative: bool) {
        *self.decorative_images.entry(site).or_insert(true) &= decorative;
    }

    pub fn record_refusal(&mut self, site: impl Into<String>, diagnostic: exact_diag::Diagnostic) {
        self.refusals
            .insert((site.into(), diagnostic.message.clone(), None), diagnostic);
    }
    pub fn refuse(&mut self, site: impl Into<String>, message: impl Into<String>) {
        self.refuse_at(site.into(), message.into(), None);
    }
    fn refuse_at(&mut self, site: String, message: String, action: Option<ActionSite>) {
        self.refusals
            .entry((site.clone(), message.clone(), action))
            .or_insert_with(|| {
                refusal(
                    STATIC,
                    message,
                    "Remove the named requirement or add its web lowering",
                )
                .actual(site)
            });
    }
    pub(crate) fn refuse_unmapped_node(
        &mut self,
        ancestor: Option<exact_plan::NodesId>,
        mut diagnostic: exact_diag::Diagnostic,
    ) {
        let owner = ancestor.map_or_else(
            || "node".into(),
            |site| {
                let owner = format!("node:{}", site.0);
                diagnostic.actual = Some(owner.clone());
                owner
            },
        );
        self.refusals
            .entry((owner, diagnostic.message.clone(), None))
            .or_insert(diagnostic);
    }
    pub fn take<T>(
        &mut self,
        site: impl Into<String>,
        result: Result<T, String>,
        placeholder: T,
    ) -> T {
        match result {
            Ok(value) => value,
            Err(why) => {
                self.refuse(site, why);
                placeholder
            }
        }
    }
    pub(crate) fn expression(
        &mut self,
        plan: &Plan,
        code: exact_plan::Code,
        scope: &crate::expr::Scope,
        site: &str,
    ) -> String {
        self.check_expression(plan, code, scope, site, None)
    }

    pub(crate) fn action_expression(
        &mut self,
        plan: &Plan,
        action: exact_plan::ActionsId,
        scope: &crate::expr::Scope,
        site: &str,
    ) -> String {
        self.check_expression(plan, plan.action(action).body, scope, site, Some(action))
    }

    fn check_expression(
        &mut self,
        plan: &Plan,
        code: exact_plan::Code,
        scope: &crate::expr::Scope,
        site: &str,
        action: Option<exact_plan::ActionsId>,
    ) -> String {
        let (value, errors) = crate::expr::collect_with_sites(plan, code, scope);
        #[cfg(test)]
        let errors = if self.first_expression_refusal {
            errors.into_iter().take(1).collect()
        } else {
            errors
        };
        for error in errors {
            let source = action.map(|id| (id, error.command_pc));
            self.refuse_at(site.into(), error.message, source);
        }
        value
    }

    pub fn diagnostics(
        &self,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Vec<exact_diag::Diagnostic> {
        let mut binding_nodes = None;
        self.refusals
            .iter()
            .map(|((site, _, action), d)| {
                let mut d = d.clone();
                let (kind, id) = site.split_once(':').unwrap_or((site, ""));
                let id = id.split(':').next().and_then(|id| id.parse::<usize>().ok());
                let node = id.and_then(|id| match kind {
                    "node" => Some(id),
                    "binding" => {
                        let owners = binding_nodes.get_or_insert_with(|| {
                            let mut owners = vec![None; plan.bindings.len()];
                            for (index, node) in plan.nodes.iter().enumerate() {
                                for binding in node.bindings.iter() {
                                    owners[binding.0 as usize].get_or_insert(index);
                                }
                            }
                            owners
                        });
                        owners.get(id).copied().flatten()
                    }
                    "handler" => plan
                        .nodes
                        .iter()
                        .position(|n| n.handlers.iter().any(|h| h.0 as usize == id)),
                    _ => None,
                });
                if let Some((id, Some(pc))) = *action {
                    d.range = d.range.or_else(|| crate::provenance::command(map, id, pc, app));
                }
                if kind == "binding" {
                    if let Some(bid) = id.filter(|&i| i < plan.bindings.len()) {
                        let b = plan.binding(exact_plan::BindingsId(bid as u32));
                        let (kind, fallback) = match b.kind {
                            exact_plan::BindingKind::Style => (
                                "style",
                                exact_kernel_style::StyleId::from_bit(u32::from(b.id))
                                    .map(|s| s.name().replace('_', "-")),
                            ),
                            exact_plan::BindingKind::Prop => (
                                "prop",
                                exact_kernel_style::PropId::from_wire(b.id).map(|p| p.name().to_owned()),
                            ),
                        };
                        let authored = node.and_then(|node| crate::provenance::binding(map, node, &b, app));
                        let name = if let Some((name, range)) = authored {
                            d.range.get_or_insert(range);
                            Some(name)
                        } else {
                            fallback.as_deref()
                        };
                        if let Some(name) = name {
                            d.actual = Some(format!("{kind} `{name}` ({site})"));
                        }
                        if b.kind == exact_plan::BindingKind::Style
                            && d.message
                                .contains("replace the unbounded result with literal arms")
                        {
                            if crate::bindings::length(&b) {
                                d.fixes[0].title = "Bind a number or choose between literal lengths with a condition".into();
                            }
                            if plan.any_instruction(vec![b.expr], |i| i.op == exact_plan::Opcode::LoadResource) {
                                d.fixes.push(exact_diag::Fix::command(
                                    "Move style values out of `app.ts`/resources into a Contract `derive` with literal arms or theme tokens",
                                    exact_diag::Applicability::None,
                                    ["exact", "--static-web", "build", "APP", "--out", "DIRECTORY"],
                                ));
                            }
                        }
                    }
                }
                d.range = d
                    .range
                    .or_else(|| node.and_then(|n| crate::provenance::range(map, n, app).ok()))
                    .or_else(|| {
                        let name = match (kind, *action) {
                            ("mutation" | "use_action", Some((id, _))) => plan.action(id).name,
                            ("slot", _) => plan.slots[id?].name,
                            // A curried argument is written at the component call.
                            ("use_action", None) => {
                                let call = exact_plan::ComponentUsesId(id? as u32);
                                let (file, (first, last)) = map.component_use(call)?;
                                return crate::provenance::location(
                                    map,
                                    file,
                                    [first.line, first.col, last.line, last.end_col],
                                    app,
                                )
                                .ok();
                            }
                            _ => return None,
                        };
                        crate::provenance::declared(map, plan.str(name), app).ok().flatten()
                    });
                d
            })
            .collect()
    }
    pub(crate) fn shared_press(&mut self, site: usize, press: &str) -> String {
        self.shared_buttons.insert(site);
        self.view_functions.constant(press, None)
    }
    pub fn one_handler(count: u32) -> Result<(), String> {
        if count > 1 {
            Err("one handler per node is required".into())
        } else {
            Ok(())
        }
    }
    pub fn handler_count(&self, plan: &Plan, count: usize) -> Result<(), String> {
        let recorded = self
            .document_handlers
            .values()
            .filter(|classes| !classes.contains("build"))
            .count();
        #[cfg(test)]
        let recorded = match self.publication_work.count_publication_handlers {
            true => (self.emitted.iter())
                .filter(|(k, classes)| k.starts_with("handler ") && !classes.contains("build"))
                .count(),
            false => recorded,
        };
        let planned = crate::regions::handler_count(plan);
        if count == recorded && count == planned {
            Ok(())
        } else {
            Err(format!(
                "Handler census: {count} emitted, {recorded} recorded, {planned} planned"
            ))
        }
    }

    pub fn want(&mut self, key: String) {
        self.expected.insert(key);
    }
    pub fn record(&mut self, key: String, class: &'static str) {
        if key.starts_with("handler ") {
            let classes = self.document_handlers.entry(key.clone()).or_default();
            classes.insert(class);
        }
        self.emitted.entry(key).or_default().insert(class);
    }
    /// Keeps the rule of a pressed style that a script can select.
    pub(crate) fn press_rule(&mut self, site: usize, rule: &str) {
        let rules = self.control_paint.entry(site).or_default();
        if !rules.contains(rule) {
            rules.push_str(rule);
        }
        self.press_rules.push((site, rule.to_owned()));
    }
    pub fn drops(&self, _key: &str) -> bool {
        #[cfg(test)]
        return self.omit.as_deref() == Some(_key);
        #[cfg(not(test))]
        false
    }
    pub fn plan(&mut self, plan: &Plan) {
        for node in plan.nodes.iter() {
            self.expected.extend(sites(&node));
            if !crate::regions::emitted_node(plan, &node) {
                self.unshown(&node);
            }
        }
        self.expected
            .extend((0..plan.resources.len()).map(|id| format!("resource {id}")));
    }
    /// Settle only sites absent from every document and template.
    pub(crate) fn unshown(&mut self, node: &exact_plan::NodesRow) {
        for key in sites(node) {
            if !self.emitted.contains_key(&key) && !self.drops(&key) {
                self.record(key, "build");
            }
        }
    }
    pub fn finish(&mut self, plan: &Plan, live: bool) -> Result<(), Box<exact_diag::Diagnostic>> {
        if !live || self.mixed {
            for (site, node) in plan.nodes.iter().enumerate() {
                for id in node.bindings.iter() {
                    let key = format!("binding {}", id.0);
                    if !self.emitted.contains_key(&key)
                        && (!active::depends(plan, plan.binding(id).expr)
                            || !crate::focus::reachable(plan, site))
                    {
                        self.record(key, "build");
                    }
                }
            }
        }
        let failures: Vec<_> = self
            .expected
            .iter()
            .filter(|key| {
                self.emitted.get(*key).is_none_or(|c| {
                    c.len() != 1 && !(self.mixed && c.iter().eq(["markup", "script"].iter()))
                })
            })
            .cloned()
            .collect();
        if failures.is_empty() {
            return Ok(());
        }
        Err(refusal(
            STATIC,
            format!("Unaccounted plan items: {}", failures.join(", ")),
            "Emit or settle every named item, or refuse its unsupported feature before publication",
        )
        .into())
    }
}

pub(crate) fn sites(node: &exact_plan::NodesRow) -> impl Iterator<Item = String> + '_ {
    let handlers = node.handlers.iter().map(|id| format!("handler {}", id.0));
    handlers.chain(node.bindings.iter().map(|id| format!("binding {}", id.0)))
}

#[cfg(test)]
impl Census {
    pub(crate) fn observe_routes(&self, plan: &mut Plan) {
        plan.facts.scan_route_patterns = self.scan_route_patterns;
        plan.facts.publication_work = self.publication_work.clone();
    }
}
