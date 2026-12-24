//! Pure-input memoization of `resource::script` across concrete documents of a publication
//! (`LLP 1243.001` D4).
//!
//! Large multi-document publications (`apps/shop`, Curve B1, Curve E2 with 256+ interactive
//! `pages="@static"` documents) project many concrete documents that share identical
//! `resource::script` inputs. This module captures the complete set of inputs that
//! `resource::script` reads from `Plan`, `Page`, and `Census` into an explicit hashable key
//! `ActivationInput`, stores the emitted `ActivationOutput`, and replays it identically on
//! cache hits. Route workers share one cache. A worker that needs a script another one is
//! computing waits for it.

use crate::census::Census;
use crate::plan::{Facts, Plan};
use crate::projection::{styles::LayoutDefaults, Page};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Complete key of every input `resource::script` reads across documents of one publication.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ActivationInput {
    route_arms: Option<BTreeMap<u32, usize>>,
    cold: crate::control::ColdControls,
    request_head_html: String,
    authored_tab_keys: BTreeSet<u32>,
    fragment_mode: Option<String>,
    unreachable_destructive: BTreeSet<u32>,
    viewport_bake_keys: Vec<(u32, bool)>,
    tx_constant_derives_hash: [u8; 32],
    mounted_shadows: BTreeSet<usize>,
    inline_ground: Option<u32>,
    flags: [bool; 22],
    /// What the page and earlier pages selected. The output holds the same flags after the
    /// script, so a page takes it only when it starts from the same ones.
    script_flags: ScriptFlags<bool>,
    selections: [bool; 11],
}

/// Complete output written by `resource::script` onto `Page` and `Census`.
struct ActivationOutput {
    activation: String,
    activation_view: Option<Range<usize>>,
    activation_module: bool,
    region_edits: Vec<crate::regions::Edit>,
    control_hooks: Option<crate::control::Hooks>,
    shape_data: String,
    view_helpers: crate::expr::Helpers,
    boot: crate::tx_lazy::Boot,
    row_helpers: String,
    drag_style: String,
    css_uses_delta: Vec<(Arc<str>, usize)>,
    // Census deltas
    layout_defaults: LayoutDefaults,
    press_rules: Vec<(usize, String)>,
    ink_order: &'static str,
    route_selectors: BTreeMap<(String, String), usize>,
    mode_css: BTreeMap<(String, usize), String>,
    emitted: BTreeMap<String, BTreeSet<&'static str>>,
    document_handlers: BTreeMap<String, BTreeSet<&'static str>>,
    emitted_handlers: usize,
    local_insets: u32,
    row_tables: BTreeSet<u32>,
    list_windows: crate::list_window::Selection,
    selections: [bool; 11],
    // Plan fact flags toggled during script generation
    expr_helpers: crate::expr::Helpers,
    flags: ScriptFlags<bool>,
    materials: BTreeSet<String>,
    local_insets_fact: u32,
}

// These selections accumulate across scripts. Use the same order to capture and replay.
fn selections<'a>(page: &'a mut Page, census: &'a mut Census) -> [&'a mut bool; 11] {
    [
        &mut page.viewport_activation,
        &mut page.has_inline_script,
        &mut page.route_href,
        &mut page.deferred_href,
        &mut page.rebind_controls,
        &mut census.root_height,
        &mut census.paired_paint,
        &mut census.input,
        &mut census.events_multiple,
        &mut census.mode_children,
        &mut census.editable_button_layout,
    ]
}

// Replay enables the flags captured for this script and preserves earlier selections.
type ScriptFlags<T> = [T; 20];

fn script_flags(facts: &Facts) -> ScriptFlags<&Cell<bool>> {
    [
        &facts.expr_finite,
        &facts.list_maximum,
        &facts.flat_view,
        &facts.view_each,
        &facts.covered_regions,
        &facts.member_collection,
        &facts.member_version,
        &facts.visit_resource_inputs,
        &facts.binding_graph,
        &facts.derive_cache,
        &facts.route_href,
        &facts.fragment_href,
        &facts.route_encode,
        &facts.embed_non_doc,
        &facts.dynamic_setter,
        &facts.transition_css,
        &facts.container_units,
        &facts.emitted_press_haptic,
        &facts.scoped_dialog,
        &facts.unscoped_dialog,
    ]
}

#[derive(Default)]
pub(crate) struct ActivationCache {
    /// `None` while a worker computes the script.
    entries: HashMap<ActivationInput, Option<Arc<ActivationOutput>>>,
    #[cfg(test)]
    pub(crate) hits: usize,
    #[cfg(test)]
    pub(crate) misses: usize,
    #[cfg(test)]
    waiting: usize,
}

#[derive(Default)]
pub(crate) struct SharedActivationCache {
    state: Mutex<ActivationCache>,
    ready: Condvar,
}

/// The right to compute one script. Dropping it hands over the output, or, after a refusal,
/// an error or a panic, lets a waiting worker compute the script.
struct Claim<'a> {
    cache: &'a SharedActivationCache,
    key: ActivationInput,
    output: Option<ActivationOutput>,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut cache = self.cache.lock();
        if let Some(output) = self.output.take() {
            #[cfg(test)]
            {
                cache.misses += 1;
            }
            cache
                .entries
                .insert(self.key.clone(), Some(Arc::new(output)));
        } else {
            cache.entries.remove(&self.key);
        }
        self.cache.ready.notify_all();
    }
}

impl SharedActivationCache {
    /// A panic leaves the table whole: it is only held to look up or replace an entry.
    pub(crate) fn lock(&self) -> MutexGuard<'_, ActivationCache> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The output for `key`, or the right to compute it.
    fn output(&self, key: ActivationInput) -> Result<Arc<ActivationOutput>, Claim<'_>> {
        let mut cache = self.lock();
        while let Some(entry) = cache.entries.get(&key) {
            if let Some(output) = entry.clone() {
                #[cfg(test)]
                {
                    cache.hits += 1;
                }
                return Ok(output);
            }
            #[cfg(test)]
            {
                cache.waiting += 1;
            }
            let woken = self.ready.wait(cache);
            cache = woken.unwrap_or_else(PoisonError::into_inner);
        }
        cache.entries.insert(key.clone(), None);
        Err(Claim {
            cache: self,
            key,
            output: None,
        })
    }
}

impl ActivationCache {
    /// Whether `resource::script` can be safely memoized for this build mode.
    pub(crate) fn eligible(plan: &Plan, census: &Census) -> bool {
        census.paint.is_none()
            && census.edit_scripts.is_none()
            && (census.development || census.sites.is_empty())
            && census.embed.is_none()
            && census.fragment.is_none()
            && plan.facts.cold_region.is_none()
    }

    pub(crate) fn key(plan: &Plan, page: &mut Page, census: &mut Census) -> ActivationInput {
        ActivationInput {
            route_arms: plan.facts.route_arms.clone(),
            cold: page.cold,
            request_head_html: page.request_head.html.clone(),
            authored_tab_keys: plan.facts.authored_tab_keys.clone(),
            fragment_mode: census.fragment_mode.clone(),
            unreachable_destructive: census.unreachable_destructive.iter().map(|n| n.0).collect(),
            viewport_bake_keys: plan
                .facts
                .viewport_bake
                .iter()
                .map(|(&k, (_, b))| (k, *b))
                .collect(),
            tx_constant_derives_hash: plan.facts.tx_constant_derives.hash(),
            mounted_shadows: census.mounted_shadows.clone(),
            inline_ground: census.inline_ground.map(|site| site.0),
            script_flags: script_flags(&plan.facts).map(Cell::get),
            selections: selections(page, census).map(|flag| *flag),
            flags: [
                census.pattern_cover,
                plan.facts.variable_address,
                census.defer_cover,
                census.defer_route_links,
                census.test_hooks,
                census.split_regions,
                census.data_regions,
                census.literal_regions,
                census.shared_region_url,
                census.region_template,
                census.route_launch,
                page.cold_control.is_some(),
                page.initial_read,
                page.window_baked,
                page.covered,
                // A control writer already removes the script on every document.
                page.stamp_keys && !crate::projection::nodes::controlled(plan),
                plan.facts.mounted_turn,
                plan.facts.live_length,
                census.row_markup.is_some(),
                plan.facts.tx_split,
                plan.facts.release_single_session,
                census.css_sheet.enabled,
            ],
        }
    }

    pub(crate) fn run(plan: &Plan, page: &mut Page, census: &mut Census) -> Result<(), String> {
        census.press_rules.clear();
        let cache = census.activation_cache.clone();
        let Some(cache) = cache.filter(|_| Self::eligible(plan, census)) else {
            return crate::resource::script(plan, page, census);
        };
        let key = Self::key(plan, page, census);
        let mut claim = match cache.output(key) {
            Ok(output) => {
                apply_output(plan, page, census, &output);
                return Ok(());
            }
            Err(claim) => claim,
        };
        let prev_emitted_handlers = census.emitted_handlers;
        let prev_css_uses = census.css_sheet.snapshot_uses();
        // What the document's own markup selected is not the script's.
        let materials = plan.facts.materials.take();
        let layout_defaults = std::mem::take(&mut census.layout_defaults);
        crate::resource::script(plan, page, census)?;
        if census.refusals.is_empty() {
            claim.output = Some(ActivationOutput {
                activation: page.activation.clone(),
                activation_view: page.activation_view.clone(),
                activation_module: page.activation_module,
                region_edits: page.region_edits.clone(),
                control_hooks: page.control_hooks.clone(),
                shape_data: page.shape_data.clone(),
                view_helpers: page.view_helpers,
                boot: page.boot,
                row_helpers: page.row_helpers.clone(),
                drag_style: page.drag_style.clone(),
                css_uses_delta: census.css_sheet.diff_uses(&prev_css_uses),
                layout_defaults: census.layout_defaults,
                press_rules: std::mem::take(&mut census.press_rules),
                ink_order: census.ink_order,
                route_selectors: census.route_selectors.clone(),
                mode_css: census.mode_css.clone(),
                emitted: census.emitted.clone(),
                document_handlers: census.document_handlers.clone(),
                emitted_handlers: census
                    .emitted_handlers
                    .saturating_sub(prev_emitted_handlers),
                local_insets: census.local_insets,
                row_tables: census.row_tables.clone(),
                list_windows: census.list_windows,
                expr_helpers: plan.facts.expr_helpers.get(),
                flags: script_flags(&plan.facts).map(Cell::get),
                selections: selections(page, census).map(|flag| *flag),
                materials: plan.facts.materials.borrow().clone(),
                local_insets_fact: plan.facts.local_insets.get(),
            });
        }
        drop(claim);
        plan.facts.materials.borrow_mut().extend(materials);
        census.layout_defaults.include(&layout_defaults);
        Ok(())
    }
}

fn apply_output(plan: &Plan, page: &mut Page, census: &mut Census, out: &ActivationOutput) {
    page.activation.clone_from(&out.activation);
    census.css_sheet.replay_uses(&out.css_uses_delta);
    page.activation_view.clone_from(&out.activation_view);
    page.activation_module = out.activation_module;
    page.region_edits.clone_from(&out.region_edits);
    page.control_hooks.clone_from(&out.control_hooks);
    page.shape_data.clone_from(&out.shape_data);
    page.view_helpers = out.view_helpers;
    page.boot = out.boot;
    page.row_helpers.clone_from(&out.row_helpers);
    page.drag_style.clone_from(&out.drag_style);

    census.layout_defaults.include(&out.layout_defaults);
    for (site, rule) in &out.press_rules {
        census.press_rule(*site, rule);
    }
    if !out.ink_order.is_empty() {
        census.ink_order = out.ink_order;
    }
    for (k, v) in &out.route_selectors {
        if census.route_selectors.get(k) != Some(v) {
            census.route_selectors.insert(k.clone(), *v);
        }
    }
    for (k, v) in &out.mode_css {
        if census.mode_css.get(k) != Some(v) {
            census.mode_css.insert(k.clone(), v.clone());
        }
    }
    for (dst, src) in [
        (&mut census.emitted, &out.emitted),
        (&mut census.document_handlers, &out.document_handlers),
    ] {
        for (k, set) in src {
            if let Some(s) = dst.get_mut(k) {
                s.extend(set.iter().copied());
            } else {
                dst.insert(k.clone(), set.clone());
            }
        }
    }
    census.emitted_handlers += out.emitted_handlers;
    census.local_insets |= out.local_insets;
    census.row_tables.extend(out.row_tables.iter().copied());
    census.list_windows.merge_from(&out.list_windows);

    let facts = &plan.facts;
    let materials = out.materials.clone();
    facts.materials.borrow_mut().extend(materials);
    facts.expr_helpers.set(out.expr_helpers);
    facts
        .local_insets
        .set(facts.local_insets.get() | out.local_insets_fact);
    for (flag, enabled) in selections(page, census).into_iter().zip(out.selections) {
        *flag |= enabled;
    }
    for (flag, enabled) in script_flags(facts).into_iter().zip(out.flags) {
        if enabled {
            flag.set(true);
        }
    }
}

#[cfg(test)]
#[path = "activation_cache_tests.rs"]
mod tests;
