use crate::events::Template;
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
    /// A build to publish, not one of `exact dev`, installs the worker that the app declares.
    pub(crate) offline: bool,
    pub(crate) test_hooks: bool,
    /// The plan of a page under test, its web sign-in and the names of its `event_streams`.
    pub(crate) test_plan: Option<(
        Box<exact_plan::Plan>,
        Option<contract::WebAuth>,
        Vec<String>,
    )>,
    pub(crate) drawings: crate::drawing::Drawings,
    pub(crate) worlds: crate::world::Worlds,
    pub(crate) surfaces: crate::world::Compiler,
    pub(crate) tooltips: contract::TooltipSettings,
    pub(crate) shortcuts: Option<crate::shortcuts::Policy>,
    pub(crate) modules: crate::modules::Modules,
    pub(crate) motion: crate::motion::Motion,
    pub(crate) media: crate::media::Media,
    pub(crate) length_stops: crate::bindings::stops::Stops,
    pub(crate) tab_keys: crate::tab_keys::Selection,
    pub(crate) frame_sizing: crate::preview::FrameSizing,
    pub control_paint: BTreeMap<usize, String>,
    /// Other sites that can print the same control number as the first site with their paint.
    pub(crate) control_aliases: BTreeMap<usize, usize>,
    /// The rules that the current page's script added to `control_paint`, in order.
    pub(crate) press_rules: Vec<(usize, String)>,
    pub layout_defaults: crate::projection::styles::LayoutDefaults,
    pub editable_button_layout: bool,
    pub input: bool,
    pub(crate) shared_buttons: BTreeSet<usize>,
    pub(crate) view_functions: crate::shapes::ViewFunctions,
    pub(crate) emitted_component_defs: BTreeSet<u32>,
    pub(crate) preemitted_arms: std::collections::HashMap<exact_plan::ArmsId, String>,
    pub(crate) member_tables: Option<String>,
    pub(crate) literal_regions: bool,
    pub(crate) region_view_code: String,
    pub(crate) row_markup: Option<std::rc::Rc<crate::markup::row::Bake>>,
    pub(crate) row_tables: BTreeSet<u32>,
    /// The panes whose content the script leaves out until their visit is on top.
    pub(crate) covered: BTreeSet<usize>,
    pub events_multiple: bool,
    pub(crate) list_windows: crate::list_window::Selection,
    pub(crate) activation_cache:
        Option<std::sync::Arc<crate::activation_cache::SharedActivationCache>>,
    pub regions: Option<serde_json::Value>,
    pub split_regions: bool,
    pub(crate) tx_split: bool,
    /// A listed route admitted the transactional split below its weight.
    pub(crate) weight_waived: bool,
    pub(crate) map_in_head: bool,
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
    /// The documents being projected keep early presses and choices (`control::large_presses`).
    pub(crate) keeps_early: bool,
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
    /// A request takes its scripts from the published page (`request_document.rs`).
    pub(crate) markup_only: bool,
    /// The view shows the answers of a request, not the first values that a build starts from.
    pub(crate) answered: bool,
    pub pattern_cover: bool,
    pub development: bool,
    pub(crate) session_selection: bool,
    pub emitted_live: bool,
    pub local_turn: bool,
    pub(crate) image_requests: BTreeSet<(String, usize)>,
    pub refusals: BTreeMap<(String, String, Option<ActionSite>), exact_diag::Diagnostic>,
    pub native: bool,
    pub fragment_mode: Option<String>,
    pub title: String,
    pub app_id: Option<String>,
    /// The document language app.json names.
    pub(crate) lang: Option<String>,
    pub(crate) mounted_refs: bool,
    pub(crate) settings: Option<crate::web_persist::Settings>,
    /// The root states that say `restore`, which only this tab keeps.
    pub(crate) restored: std::collections::BTreeSet<String>,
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
    pub(crate) sides: crate::projection::styles::Sides,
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
    /// The build only checks the app, so the release decides which routes load separately.
    pub check_only: bool,
    pub jobs: crate::CheckJobs,
    /// The page around an embedded module owns the fit, also while the excluded arms are checked.
    pub outer_fit: bool,
    pub keep_omitted_style_reader: bool,
    pub edit_environment: String,
    pub shadow_edit: Option<ShadowEdit>,
    pub paint: Option<crate::paint_edit::Preparation>,
    pub edit_scripts: Option<crate::tokens::EditScripts>,
    pub asset_cache: Option<std::sync::Arc<crate::assets::Cache>>,
    pub app_bundle: Option<exact_js_ts_build::AppBundleCache>,
    pub app_code: Option<crate::app_data::code::Cache>,
    #[cfg(test)]
    pub asset_work: (usize, usize),
    /// Some documents of this publication are static and others live, so an item may be markup in one and script in another.
    pub mixed: bool,
    /// The routes with a document whose script runs turns (`Page::turns`).
    pub(crate) scripted: BTreeSet<usize>,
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
    scripted: BTreeSet<usize>,
    emitted_live: bool,
    local_turn: bool,
    input: bool,
    events_multiple: bool,
    mode_children: bool,
    editable_button_layout: bool,
    emitted_handlers: usize,
    route_selectors: BTreeMap<(String, String), usize>,
    image_requests: BTreeSet<(String, usize)>,
    refusals: BTreeMap<(String, String, Option<ActionSite>), exact_diag::Diagnostic>,
    emitted: BTreeMap<String, BTreeSet<&'static str>>,
    document_handlers: BTreeMap<String, BTreeSet<&'static str>>,
    row_tables: BTreeSet<u32>,
    covered: BTreeSet<usize>,
    shared_buttons: BTreeSet<usize>,
    layout_defaults: crate::projection::styles::LayoutDefaults,
    press_rules: Vec<(usize, String)>,
    styles: BTreeMap<usize, String>,
    site_patches: Vec<(usize, serde_json::Value)>,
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
            control_aliases: self.control_aliases.clone(),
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
        self.settings = web_persist::Settings::read(manifest, plan, &self.restored).map_err(
            input_error("Declare root persisted states in web_settings.slots in app.json"),
        )?;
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

    pub(crate) fn inputs(&self) -> impl Fn() -> Self + Send + Sync + use<> {
        crate::route_documents::worker_inputs!(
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
            control_aliases,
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
            prepare_requests,
            title,
            lang,
            app_id,
            mounted_refs,
            settings,
            restored,
            keeps_early,
            web_auth,
            webpage_origin,
            scheme_cookie,
            pointer,
            edit_scheme,
            mixed,
        )
    }

    pub(crate) fn worker(&self) -> impl Fn() -> Self + Send + Sync + '_ {
        let inputs = self.inputs();
        let sheet = &self.css_sheet;
        let shared_cache = self.activation_cache.as_ref();
        move || {
            let mut local = inputs();
            local.css_sheet = sheet.for_thread();
            local.activation_cache = shared_cache.cloned();
            local
        }
    }

    /// Whether [`Self::view_worker`] has all that this page's view reads. An embed, an edit and a
    /// page with fixed choices keep state here that only their own thread can use.
    pub(crate) fn shares_view(&self) -> bool {
        self.development
            && self.fragment.is_none()
            && self.fragment_mode.is_none()
            && self.embed.is_none()
            && self.paint.is_none()
            && self.edit_scripts.is_none()
            && self.shadow_edit.is_none()
            && self.row_markup.is_none()
            && self.literal_window.is_none()
            && !self.region_template
    }

    /// [`Self::worker`] for a part of the view of this page.
    pub(crate) fn view_worker(&self) -> impl Fn() -> Self + Send + Sync + '_ {
        let worker = self.worker();
        let sites = self.sites.len();
        let selections = self
            .selections
            .as_ref()
            .map(crate::provenance::Selections::worker);
        let (mounted_shadows, inline_ground) = (&self.mounted_shadows, self.inline_ground);
        let unreachable_destructive = &self.unreachable_destructive;
        move || Self {
            sites: vec![serde_json::Value::Null; sites],
            selections: selections.as_ref().map(|selections| selections()),
            mounted_shadows: mounted_shadows.clone(),
            unreachable_destructive: unreachable_destructive.clone(),
            inline_ground,
            ..worker()
        }
    }

    fn extract_worker_delta(
        &mut self,
        next_sheet: crate::css_sheet::Sheet,
        next_mixed: bool,
    ) -> WorkerCensusDelta {
        let styles = std::mem::take(&mut self.styles);
        let mut site_patches = Vec::new();
        if !self.sites.is_empty() {
            for &id in styles.keys() {
                if let Some(slot) = self.sites.get_mut(id) {
                    let patch = std::mem::take(slot);
                    if !patch.is_null() {
                        site_patches.push((id, patch));
                    }
                }
            }
        }
        WorkerCensusDelta {
            boots: std::mem::take(&mut self.boots),
            css_sheet: std::mem::replace(&mut self.css_sheet, next_sheet),
            mixed: std::mem::replace(&mut self.mixed, next_mixed),
            scripted: std::mem::take(&mut self.scripted),
            emitted_live: std::mem::take(&mut self.emitted_live),
            local_turn: std::mem::take(&mut self.local_turn),
            input: std::mem::take(&mut self.input),
            events_multiple: std::mem::take(&mut self.events_multiple),
            mode_children: std::mem::take(&mut self.mode_children),
            editable_button_layout: std::mem::take(&mut self.editable_button_layout),
            emitted_handlers: std::mem::take(&mut self.emitted_handlers),
            route_selectors: std::mem::take(&mut self.route_selectors),
            image_requests: std::mem::take(&mut self.image_requests),
            refusals: std::mem::take(&mut self.refusals),
            emitted: std::mem::take(&mut self.emitted),
            document_handlers: std::mem::take(&mut self.document_handlers),
            row_tables: std::mem::take(&mut self.row_tables),
            covered: std::mem::take(&mut self.covered),
            shared_buttons: std::mem::take(&mut self.shared_buttons),
            layout_defaults: std::mem::take(&mut self.layout_defaults),
            press_rules: std::mem::take(&mut self.press_rules),
            styles,
            site_patches,
            #[cfg(test)]
            thread: std::thread::current().id(),
            #[cfg(test)]
            row_label_scans: self.publication_work.row_label_scans.replace(0),
            #[cfg(test)]
            native_route_invariants: self.publication_work.native_route_invariants.replace(0),
        }
    }

    /// Extract and reset the `Send` accumulated delta produced by a worker `Census` so the
    /// worker can reuse immutable inputs across items.
    pub(crate) fn take_worker_delta(
        &mut self,
        initial_mixed: bool,
        base_control_paint: &BTreeMap<usize, String>,
    ) -> WorkerCensusDelta {
        let next_sheet = self.css_sheet.for_thread();
        if !self.press_rules.is_empty() {
            self.control_paint.clone_from(base_control_paint);
        }
        self.extract_worker_delta(next_sheet, initial_mixed)
    }

    /// Extract the `Send` accumulated delta produced by a worker `Census` that projected whole
    /// documents. What describes one document stays with the worker, which has written it.
    pub(crate) fn into_worker_delta(mut self) -> WorkerCensusDelta {
        self.document_handlers.clear();
        self.shared_buttons.clear();
        self.layout_defaults = Default::default();
        self.press_rules.clear();
        self.styles.clear();
        self.mode_children = false;
        self.extract_worker_delta(crate::css_sheet::Sheet::default(), false)
    }

    /// Merge a completed worker delta back into the publication `Census` in deterministic order.
    pub(crate) fn merge_worker(&mut self, other: WorkerCensusDelta, offset: usize) {
        self.boots.extend(other.boots);
        self.css_sheet.merge(other.css_sheet, offset);
        self.mixed |= other.mixed;
        self.scripted.extend(other.scripted);
        self.emitted_live |= other.emitted_live;
        self.local_turn |= other.local_turn;
        self.input |= other.input;
        self.events_multiple |= other.events_multiple;
        self.mode_children |= other.mode_children;
        self.editable_button_layout |= other.editable_button_layout;
        self.emitted_handlers += other.emitted_handlers;
        self.route_selectors.extend(other.route_selectors);
        self.image_requests.extend(other.image_requests);
        for (k, d) in other.refusals {
            self.refusals.entry(k).or_insert(d);
        }
        for (k, classes) in other.emitted {
            self.emitted.entry(k).or_default().extend(classes);
        }
        for (k, classes) in other.document_handlers {
            self.document_handlers.entry(k).or_default().extend(classes);
        }
        self.row_tables.extend(other.row_tables);
        self.covered.extend(other.covered);
        self.shared_buttons.extend(other.shared_buttons);
        self.layout_defaults.include(&other.layout_defaults);
        for (site, rule) in other.press_rules {
            self.press_rule(site, &rule);
        }
        if self.inspector.is_none() {
            self.styles.extend(other.styles);
            for (id, mut patch) in other.site_patches {
                if let Some(site) = self.sites.get_mut(id) {
                    if let Some(obj) = patch.as_object_mut() {
                        if let Some(layout) = obj.remove("button_layout") {
                            site["button_layout"] = layout;
                        }
                        if let Some(tuple) = obj.remove("tuple") {
                            site["tuple"] = tuple;
                        }
                        if let Some(tokens) = obj
                            .get_mut("site")
                            .and_then(|s| s.as_object_mut())
                            .and_then(|s| s.remove("tokens"))
                        {
                            site["site"]["tokens"] = tokens;
                        }
                    }
                }
            }
        }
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
        let note = crate::route_results::note(plan, self, action, scope, site);
        let body = plan.action(action).body;
        note + &self.check_expression(plan, body, scope, site, Some(action))
    }

    fn check_expression(
        &mut self,
        plan: &Plan,
        code: exact_plan::Code,
        scope: &crate::expr::Scope,
        site: &str,
        action: Option<exact_plan::ActionsId>,
    ) -> String {
        let mut scope = scope.clone();
        scope.shares_fns = true;
        scope.action = action;
        let (value, errors) = crate::expr::collect_with_sites(plan, code, &scope);
        #[cfg(test)]
        let errors = if self.first_expression_refusal {
            errors.into_iter().take(1).collect()
        } else {
            errors
        };
        for error in errors {
            let place = |id| error.command_pc.map(|pc| plan.authored_place(id, pc));
            let source = action.map(|id| (id, place(id)));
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
        let mut refused_resources = None;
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
                        if matches!(kind, "plan" | "region") {
                            let missing = crate::bindings::missing::range(plan, map, app, &d.message);
                            if missing.is_some() {
                                return missing;
                            }
                        }
                        let name = match (kind, *action) {
                            ("plan", _) => {
                                let names = refused_resources.get_or_insert_with(|| {
                                    let mut names = BTreeMap::new();
                                    for row in plan.resources.iter() {
                                        if let Some(why) = crate::resource::sources::refusal(plan, row) {
                                            names.entry(why).or_insert(row.name);
                                        }
                                    }
                                    names
                                });
                                *names.get(&d.message)?
                            }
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
        // A refused handler has its own message, and no record.
        let refused = (self.refusals.keys())
            .filter_map(|(site, ..)| site.strip_prefix("handler:"))
            .collect::<BTreeSet<_>>();
        if count == recorded && count <= planned && planned - count <= refused.len() {
            Ok(())
        } else {
            Err(format!(
                "Handler census: {count} emitted, {recorded} recorded, {planned} planned{}",
                self.miscounted(plan)
            ))
        }
    }

    /// The handlers that the plan and the script do not share, by their places in the source.
    fn miscounted(&self, plan: &Plan) -> String {
        const NAMED: usize = 10;
        let id = |key: &str, kind| key.strip_prefix(kind)?.parse::<u32>().ok();
        let recorded: BTreeSet<_> = (self.document_handlers.iter())
            .filter(|(_, classes)| !classes.contains("build"))
            .filter_map(|(key, _)| id(key, "handler "))
            .collect();
        let refused: BTreeSet<_> = (self.refusals.keys())
            .filter_map(|(site, ..)| id(site, "handler:"))
            .collect();
        let planned: BTreeSet<_> = (crate::regions::planned_handlers(plan))
            .map(|id| id.0)
            .collect();
        let lost = &(&planned - &recorded) - &refused;
        let extra = &recorded - &planned;
        let mut text = String::new();
        for (what, ids) in [
            ("Planned and not emitted", lost),
            ("Emitted and not planned", extra),
        ] {
            // Copies of a component share their places.
            let mut places = BTreeMap::<String, usize>::new();
            for (site, node) in plan.nodes.iter().enumerate() {
                for handler in node.handlers.iter().filter(|id| ids.contains(&id.0)) {
                    let place = handler_place(plan, site, handler);
                    *places.entry(place).or_default() += 1;
                }
            }
            let mut names = Vec::new();
            let mut rest = ids.len();
            for (place, copies) in places.into_iter().take(NAMED) {
                rest -= copies;
                names.push(if copies == 1 {
                    place
                } else {
                    format!("{place} ({copies} times)")
                });
            }
            if !names.is_empty() {
                text.push_str(&format!(". {what}: {}", names.join(", ")));
                text.push_if(rest > 0, &format!(" and {rest} more"));
            }
        }
        text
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
    pub(crate) fn control_number(&self, site: usize) -> Option<usize> {
        self.control_paint
            .contains_key(&site)
            .then_some(site)
            .or_else(|| self.control_aliases.get(&site).copied())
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
        for (idx, node) in plan.nodes.iter().enumerate() {
            let node_id = exact_plan::NodesId(idx as u32);
            self.expected.extend(sites(node_id, &node));
            if !crate::regions::emitted_node(plan, &node) {
                self.unshown(node_id, &node);
            }
        }
        self.expected
            .extend((0..plan.resources.len()).map(|id| format!("resource {id}")));
    }
    /// Each document numbers the resources that its own page reads (`page_data`), so the
    /// publication as a whole accounts for none.
    pub(crate) fn own_resources(&mut self) {
        self.mixed = true;
        self.expected.retain(|key| !key.starts_with("resource "));
    }
    /// Settle only sites absent from every document and template.
    pub(crate) fn unshown(&mut self, node_id: exact_plan::NodesId, node: &exact_plan::NodesRow) {
        for key in sites(node_id, node) {
            if !self.emitted.contains_key(&key) && !self.drops(&key) {
                self.record(key, "build");
            }
        }
    }
    pub fn finish(
        &mut self,
        plan: &Plan,
        live: bool,
        documents: &[(String, String)],
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Result<(), Box<exact_diag::Diagnostic>> {
        let shown_arms = std::cell::LazyCell::new(|| crate::focus::shown_arms(plan));
        let shows =
            |node: &exact_plan::NodesRow| node.arm.is_none_or(|arm| shown_arms[arm.0 as usize]);
        // A handler that never shows cannot change what a page without a script holds.
        let written = std::cell::LazyCell::new(|| {
            let shown = plan.view_nodes().filter(|(_, node)| shows(node));
            active::written_by(plan, shown.flat_map(|(_, node)| node.handlers.iter()))
        });
        for (idx, node) in plan.nodes.iter().enumerate() {
            let node_id = exact_plan::NodesId(idx as u32);
            if sites(node_id, &node).all(|key| self.emitted.contains_key(&key)) {
                continue;
            }
            if !shows(&node) || !crate::regions::included(plan, node.parent, node.arm) {
                self.unshown(node_id, &node);
            } else if !live || self.mixed {
                for id in node.bindings.iter() {
                    let key = binding_key(node_id, id);
                    if !self.emitted.contains_key(&key)
                        && !active::reads_any(plan, plan.binding(id).expr, &written)
                    {
                        self.record(key, "build");
                    }
                }
            }
        }
        let mut failures = self.failures();
        if !failures.is_empty() && !plan.routes.is_empty() {
            let views = crate::regions::route_views(plan, documents);
            // Each page of an app without a routed session starts from the first values, so a
            // write on another page changes nothing here. A script with turns still has to hold the
            // binding.
            let apart = !crate::routes::stateful(plan);
            let written: Vec<_> = (views.iter())
                .map(|view| {
                    std::cell::LazyCell::new(move || {
                        let nodes = view.view_nodes().filter(|(_, node)| {
                            shows(node) && crate::regions::emitted_node(view, node)
                        });
                        active::written_on(view, nodes.flat_map(|(_, node)| node.handlers.iter()))
                    })
                })
                .collect();
            for (idx, node) in plan.nodes.iter().enumerate() {
                let node_id = exact_plan::NodesId(idx as u32);
                let pages: Vec<_> = (views.iter().zip(&written).enumerate())
                    .filter(|(_, (view, _))| crate::regions::included(view, node.parent, node.arm))
                    .collect();
                if pages.is_empty() {
                    self.unshown(node_id, &node);
                } else if apart && !pages.iter().any(|(route, _)| self.scripted.contains(route)) {
                    for id in node.bindings.iter() {
                        let key = binding_key(node_id, id);
                        let expr = plan.binding(id).expr;
                        if !self.emitted.contains_key(&key)
                            && !self.drops(&key)
                            && !(pages.iter())
                                .any(|(_, (view, written))| active::reads_any(view, expr, written))
                        {
                            self.record(key, "build");
                        }
                    }
                }
            }
            failures = self.failures();
        }
        if failures.is_empty() {
            return Ok(());
        }
        let items = format!("Unaccounted plan items: {}", failures.join(", "));
        let mut lost = (plan.nodes.iter().enumerate()).filter(|(idx, node)| {
            sites(exact_plan::NodesId(*idx as u32), node)
                .any(|key| !self.emitted.contains_key(&key))
        });
        let range = |site| crate::provenance::range(map, site, app).ok();
        let first = lost.next();
        let unseen = (first.iter().cloned().chain(lost))
            .find(|(_, node)| !plan.routes.is_empty() && node.arm.is_some());
        let mut refused = match &unseen {
            Some(_) => refusal(
                STATIC,
                format!("{items}. The build cannot tell whether a route shows this view"),
                "Remove the view, or compare `top(nav).name` with the name of a route in its condition",
            ),
            None => refusal(
                STATIC,
                items,
                "Emit or settle every named item, or refuse its unsupported feature before publication",
            ),
        };
        refused.range = unseen.or(first).and_then(|(site, _)| range(site));
        Err(refused.into())
    }

    /// The items that no document or script accounts for.
    fn failures(&self) -> Vec<String> {
        let unsettled = |key: &&String| {
            self.emitted.get(*key).is_none_or(|c| {
                c.len() != 1 && !(self.mixed && c.iter().eq(["markup", "script"].iter()))
            })
        };
        self.expected.iter().filter(unsettled).cloned().collect()
    }
}

fn handler_place(plan: &Plan, site: usize, id: exact_plan::HandlersId) -> String {
    let handler = plan.handler(id);
    let event = plan
        .view_event_name(&handler)
        .unwrap_or(handler.event.name());
    let element = plan
        .places
        .and_then(|(map, app)| crate::provenance::element(map, site, app));
    match element {
        Some((place, element)) => format!("{place} `{event}` on `{element}`"),
        None => format!("`{event}` of node {site}"),
    }
}

/// Nodes can share a binding range, so a binding is accounted for at each node.
pub(crate) fn binding_key(node: exact_plan::NodesId, id: exact_plan::BindingsId) -> String {
    format!("binding {}:{}", node.0, id.0)
}

pub(crate) fn sites(
    node_id: exact_plan::NodesId,
    node: &exact_plan::NodesRow,
) -> impl Iterator<Item = String> + '_ {
    let handlers = node.handlers.iter().map(|id| format!("handler {}", id.0));
    handlers.chain(node.bindings.iter().map(move |id| binding_key(node_id, id)))
}

#[cfg(test)]
impl Census {
    pub(crate) fn observe_routes(&self, plan: &mut Plan) {
        plan.facts.scan_route_patterns = self.scan_route_patterns;
        plan.facts.publication_work = self.publication_work.clone();
    }
}
