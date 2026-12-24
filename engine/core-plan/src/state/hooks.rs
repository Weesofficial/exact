//! Optional origin action hooks, direct slot settlement, and state inspection helpers
//! on [`Session`] (non-`no_std` builds only; zero cost when unused).
#![cfg(not(exact_core_no_std))]

use super::*;
use crate::sites::{node_bindings, BindingKey};
use alloc::rc::Rc;
use core::cell::RefCell;
use exact_core_eval::ResourcePart;

mod geometry;
pub use geometry::geometry_record;
pub(super) use geometry::Geometry;

/// A session's host preferences for declared root `state ... persist` values.
/// Return `None` for absent or unreadable settings. Saves follow accepted turns.
pub trait RootSettings: Send + Sync {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value>;
    fn save(&self, plan: &Plan, id: SlotsId, value: &Value);
}

/// Visit each mounted slot in document order, including rows without a plan site.
fn preorder<'a>(
    reader: &'a exact_core::scene_delta::ReaderProjection,
    roots: &[SlotId],
) -> impl Iterator<Item = (u32, SlotId)> + 'a {
    let mut stack: Vec<_> = roots.iter().rev().map(|&slot| (0, slot)).collect();
    core::iter::from_fn(move || {
        let (depth, slot) = stack.pop()?;
        let order = reader.child_order(slot);
        stack.extend(
            (0..order.len())
                .rev()
                .filter_map(|i| Some((depth + 1, order.get(i)?))),
        );
        Some((depth, slot))
    })
}

impl State {
    fn resource_flag(&self, index: usize, part: ResourcePart) -> bool {
        self.data
            .as_ref()
            .and_then(|data| self.graph.slots.get(data.cell(index, part)))
            .is_some_and(|slot| slot.value == Value::Bool(true))
    }
}

impl<const DATA: bool, const SELECT: u32> Admitted<DATA, SELECT> {
    /// Attach a store before boot. A plan without a store uses its initializers.
    pub fn set_root_settings(&mut self, settings: alloc::sync::Arc<dyn RootSettings>) {
        self.settings = Some(settings);
    }

    /// The attached store, for a host that shares it between sessions.
    pub fn root_settings(&self) -> Option<&alloc::sync::Arc<dyn RootSettings>> {
        self.settings.as_ref()
    }
}

/// Hook registered by an origin collection engine to observe marked action write sites
/// and receive per-commit conclusion notifications.
pub trait ActionHook {
    /// Byte offsets (ascending) of marked write sites in `action`, or `None` for plain eval.
    fn markers(&self, action: ActionsId) -> Option<&[u32]>;

    /// Evaluate a marked action with `exact_core_eval::run_marked`, pushing any staged
    /// collection writes (`window`, `pending`, `result`) into `writes` and log lines into `journal`.
    #[allow(clippy::too_many_arguments)]
    fn eval_marked(
        &mut self,
        plan: &Plan,
        action: ActionsId,
        steps: &[Step],
        scope: &mut dyn Scope,
        slot_values: &[Value],
        writes: &mut Vec<(SlotsId, Value)>,
        journal: &mut Vec<String>,
    ) -> Result<(), Trap>;

    /// Invoked once per `settle` commit boundary (`refused == true` when rolled back).
    fn commit_concluded(&mut self, refused: bool);
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Open a modal dialog by `id` (for declarative `command="show-modal"` invoker buttons).
    pub fn open_modal(&mut self, id: &str) {
        if let Some(state) = self.state.as_mut() {
            state.open_modals.retain(|m| m != id);
            state.open_modals.push(id.to_owned());
        }
    }

    /// Install an optional marked-action hook (used by `exact-engine-origin`).
    pub fn set_action_hook(&mut self, hook: Option<Rc<RefCell<dyn ActionHook>>>) {
        if let Some(state) = self.state.as_mut() {
            state.action_hook = hook;
        }
    }

    /// A hook can evaluate write arguments outside the admitted plan.
    pub fn needs_geometry(&self, used: &crate::Counts) -> bool {
        let hooked = self.state.as_ref().is_some_and(|s| s.action_hook.is_some());
        hooked || used.contains_key("stdlib.frame") || used.contains_key("stdlib.measure")
    }

    /// Install each element's border box `[x, y, width, height]` and viewport override
    /// from one publication for `measure(id)` and `frame(id)` during action evaluation.
    pub fn set_action_frames(
        &mut self,
        layout: BTreeMap<String, [f64; 4]>,
        transformed: BTreeMap<String, [f64; 4]>,
    ) {
        if let Some(state) = self.state.as_mut() {
            state.geometry_frames.frames = layout;
            state.geometry_frames.transformed = transformed;
        }
    }

    /// Enable account mode (`exactAccount` caching and sealed header handles) on this session.
    pub fn enable_accounts(&mut self) -> Option<String> {
        if !DATA {
            return None;
        }
        self.state
            .as_mut()?
            .data
            .as_mut()
            .map(|d| d.enable_accounts())
    }

    /// Return the 32-hex-digit account header seal when account mode is active.
    pub fn account_seal(&self) -> Option<&str> {
        if !DATA {
            return None;
        }
        self.state.as_ref()?.data.as_ref()?.account_seal()
    }

    /// Settle explicit root-slot writes and journal lines as one transactional turn.
    pub fn write_slots(
        &mut self,
        writes: Vec<(SlotsId, Value)>,
        journal: Vec<String>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.settle_intents(ActionIntents {
            writes,
            journal,
            ..Default::default()
        })
    }

    /// Write port facts that stand through a refused publication rollback: immediate reads
    /// observe the new values and the next settled turn propagates them through the graph.
    pub fn set_slots_direct(&mut self, writes: &[(SlotsId, Value)]) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        for (slot, value) in writes {
            if let Some(existing) = state
                .pending_direct_slots
                .iter_mut()
                .find(|(id, _)| id == slot)
            {
                existing.1 = value.clone();
            } else {
                state.pending_direct_slots.push((*slot, value.clone()));
            }
        }
    }

    /// All journal lines recorded so far on this session.
    pub fn journal_lines(&self) -> &[String] {
        &self.journal
    }

    /// Innermost repeat input and its current position in the collection.
    pub fn repeated_item(&self, target: SlotId) -> Option<(&Value, usize)> {
        self.occurrence(target)?.1.item(0)
    }

    /// Plan declaration node for a mounted `SlotId`, whether static or inside a repeated region.
    pub fn site_of(&self, target: SlotId) -> Option<exact_plan::NodesId> {
        self.occurrence(target)
            .map(|(id, _)| exact_plan::NodesId(*id))
            .or_else(|| self.mounted.node(target))
    }

    /// Measurement candidates installed by the last committed presentation turn.
    pub fn text_reservation(&self, id: SlotId) -> Option<&str> {
        self.state.as_ref()?.live_times.as_ref()?.reservation(id)
    }

    /// Armed timers and their next firing timestamp in milliseconds.
    pub fn armed_timers(&self) -> Vec<(usize, f64)> {
        let Some(state) = self.state.as_ref() else {
            return Vec::new();
        };
        state
            .timers
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.armed && slot.next_ms.is_finite())
            .map(|(i, slot)| (i, slot.next_ms))
            .chain((state.instance_timers.iter()).filter_map(|((i, _), t)| {
                (t.slot.armed && t.slot.next_ms.is_finite()).then_some((*i, t.slot.next_ms))
            }))
            .collect()
    }

    /// Whether `id` is currently a live mounted `SlotId` in the scene.
    pub fn is_live_slot(&self, id: SlotId) -> bool {
        self.mounted.node(id).is_some() || self.occurrence(id).is_some()
    }

    /// Read a root slot's committed value by its declared Contract name.
    pub fn slot_by_name(&self, name: &str) -> Option<&Value> {
        let index = self
            .plan
            .slots
            .iter()
            .position(|row| row.owner.is_none() && self.plan.str(row.name) == name)?;
        self.slot(SlotsId(index as u32))
    }

    /// Read a root derive's committed value by its declared Contract name.
    pub fn derive_by_name(&self, name: &str) -> Option<&Value> {
        let index = self
            .plan
            .derives
            .iter()
            .position(|row| row.owner.is_none() && self.plan.str(row.name) == name)?;
        self.derive(exact_plan::DerivesId(index as u32))
    }

    fn resource_index(&self, name: &str) -> Option<usize> {
        if !DATA {
            return None;
        }
        self.plan
            .resources
            .iter()
            .position(|row| self.plan.str(row.name) == name)
    }

    /// Read the canonical asked arguments held for root resource `name`, if any.
    pub fn resource_asked_by_name(&self, name: &str) -> Option<&[Value]> {
        let index = self.resource_index(name)?;
        self.state.as_ref()?.data.as_ref()?.resource_asked(index)
    }

    /// Read a scalar resource's settled value by its declared Contract name.
    pub fn resource_by_name(&self, name: &str) -> Option<&Value> {
        self.resource_value(self.resource_index(name)?)
    }

    /// Committed tail cells for a paginated resource in the development snapshot.
    pub fn resource_tail(&self, name: &str) -> Option<[Value; exact_core_data::PAGE_CELLS]> {
        let state = self.state.as_ref()?;
        let row = self
            .plan
            .resource_pages
            .iter()
            .find(|row| self.plan.str(self.plan.resource(row.resource).name) == name)?;
        let start = state.data.as_ref()?.cell(
            row.resource.0 as usize,
            exact_core_eval::ResourcePart::HasMore,
        );
        Some(core::array::from_fn(|offset| {
            state.graph.slots[start + offset].value.clone()
        }))
    }

    /// Return `(pending, failed, current, value, failure_message)` for resource `name` from the
    /// committed state graph.
    pub fn resource_snapshot(
        &self,
        name: &str,
    ) -> Option<(bool, bool, bool, Value, Option<String>)> {
        let i = self.resource_index(name)?;
        let (pending, _, current, value, failure) = self.resource_snapshot_at(i)?;
        let value = value.or_else(|| self.resource_value(i).cloned())?;
        Some((pending, failure.is_some(), current, value, failure))
    }

    /// The committed option record for a view that reads `failure(resource)`.
    pub fn resource_failure(&self, index: usize) -> Value {
        self.state
            .as_ref()
            .and_then(|s| {
                s.failure_cell(index)
                    .map(|cell| s.graph.slots[cell].value.clone())
            })
            .unwrap_or(Value::NONE)
    }

    /// The projection reads (pending, placeholder, current, value, failure).
    /// A released value stays in the plan until the projection reads it.
    pub fn resource_snapshot_at(
        &self,
        i: usize,
    ) -> Option<(bool, bool, bool, Option<Value>, Option<String>)> {
        use exact_core_eval::ResourcePart::{Current, Failed, Pending};
        let state = self.state.as_ref()?;
        let data = state.data.as_ref()?;
        self.plan.resources.get(i)?;
        let flag = |part| state.resource_flag(i, part);
        let failure = match self.failed_resource(i) {
            Some((FailureTarget::Head(_), message)) => Some(message.to_owned()),
            _ => None,
        };
        let pending = flag(Pending);
        let released = state.released_baked(i).is_some_and(|b| !b.kept.get());
        let value = if released && !pending {
            None
        } else {
            self.resource_value(i).cloned()
        };
        let placeholder = failure.is_none()
            && (flag(Failed) || (pending && value.as_ref() == Some(data.stand_in(i))));
        Some((pending, placeholder, flag(Current), value, failure))
    }

    #[cfg(not(exact_core_product))]
    pub fn sent(&self, source: StrId) -> Option<(u64, &[Value])> {
        let (count, args) = self.state.as_ref()?.sent.as_ref()?.get(&source.0)?;
        Some((*count, args))
    }

    /// Return `(pending, failure_value)` for mutation `name` from the committed state graph.
    pub fn mutation_snapshot(&self, name: &str) -> Option<(bool, Value)> {
        if !DATA {
            return None;
        }
        let state = self.state.as_ref()?;
        let i = self
            .plan
            .mutations
            .iter()
            .position(|r| self.plan.str(r.name) == name)?;
        let value = |failure| {
            state
                .graph
                .slots
                .get(data::mutation_cell(state.mutation_start, i, failure))
                .map(|s| &s.value)
        };
        let pending = value(false) == Some(&Value::Bool(true));
        let failure = value(true).cloned().unwrap_or(Value::NONE);
        Some((pending, failure))
    }

    /// Return the encoded `(action_id << 32) | pc` of the last `StoreSlot` that wrote `slot`
    /// during the most recent action invocation.
    pub fn last_write_pc(&self, slot: SlotsId) -> Option<u64> {
        self.state
            .as_ref()?
            .last_write_pcs
            .borrow()
            .iter()
            .rev()
            .find(|(s, _)| *s == slot)
            .map(|(_, pc)| *pc)
    }

    /// Clear recorded action write PCs so non-action turns do not inherit them.
    pub fn clear_last_write_pcs(&self) {
        if let Some(state) = self.state.as_ref() {
            state.last_write_pcs.borrow_mut().clear();
        }
    }

    fn failed_resource(&self, index: usize) -> Option<(FailureTarget, &str)> {
        use exact_core_eval::ResourcePart::{Failed, FailedMore, FailureMore};
        if !DATA || index >= self.plan.resources.len() {
            return None;
        }
        let state = self.state.as_ref()?;
        let data = state.data.as_ref()?;
        let message = |cell: usize| {
            let Value::Option(Some(inner)) = &state.graph.slots.get(cell)?.value else {
                return None;
            };
            let Value::Record(fields) = inner.as_ref() else {
                return None;
            };
            fields.get(1)?.as_str()
        };
        if state.resource_flag(index, Failed) {
            let detail = state
                .failure_cell(index)
                .and_then(message)
                .or_else(|| data.failure_message(index))
                .unwrap_or("failed");
            return Some((FailureTarget::Head(index), detail));
        }
        if SELECT & crate::PAGINATED != 0
            && self
                .plan
                .pagination(exact_plan::ResourcesId(index as u32))
                .is_some()
            && state.resource_flag(index, FailedMore)
        {
            let detail = message(data.cell(index, FailureMore)).unwrap_or("failed");
            return Some((FailureTarget::Tail(index), detail));
        }
        None
    }

    /// Return the declared name and active failure message, including a failed page tail.
    pub fn failed_resources(&self) -> Vec<(String, String)> {
        self.plan
            .resources
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let (_, message) = self.failed_resource(index)?;
                Some((self.plan.str(row.name).to_owned(), message.to_owned()))
            })
            .collect()
    }

    fn mounted_context(
        &self,
        slot: SlotId,
    ) -> Option<(exact_plan::NodesId, Option<&Context<Value>>)> {
        if let Some((id, ctx)) = self.occurrence(slot) {
            return Some((exact_plan::NodesId(*id), Some(ctx)));
        }
        let id = self
            .mounted
            .node(slot)
            .or_else(|| self.core.declaration(slot).map(exact_plan::NodesId))?;
        Some((id, None))
    }

    /// Evaluate all currently mounted `Canvas` nodes whose declared surface is in `drawers`,
    /// returning `(slot_id, surface_name, arg_names, arg_values)` in document preorder.
    pub fn evaluate_canvas_surfaces(
        &self,
        roots: &[SlotId],
        drawers: &alloc::collections::BTreeSet<String>,
    ) -> Vec<(SlotId, String, Vec<String>, Vec<Value>)> {
        let p = &*self.plan;
        if p.surfaces.is_empty() || drawers.is_empty() {
            return Vec::new();
        }
        let changes = BTreeMap::new();
        let reader = self.core.reader();
        preorder(&reader, roots)
            .filter_map(|(_, slot)| {
                let (id, ctx) = self.mounted_context(slot)?;
                let row = p.node(id);
                if row.node_type != crate::vocab::NodeType::Canvas as u8 {
                    return None;
                }
                let surface = p.surface(row.surface?);
                let name = p.str(surface.name);
                if !drawers.contains(name) {
                    return None;
                }
                let mut names = Vec::with_capacity(surface.args.len as usize);
                let mut values = Vec::with_capacity(surface.args.len as usize);
                for arg_id in surface.args.iter() {
                    let arg = p.surface_arg(arg_id);
                    let value = if let Some(state) = self.state.as_ref() {
                        let steps = exact_core_eval::lower(&p.code_at(arg.expr)).ok()?;
                        let mut image = Image::<DATA>::new(state, &changes);
                        if let Some(ctx) = ctx {
                            image.context = ctx.clone();
                        }
                        exact_core_eval::run(&steps, p, &mut image).ok()?
                    } else {
                        crate::computed::scalar_value(p, arg.expr)?
                    };
                    names.push(p.str(arg.name).to_owned());
                    values.push(value);
                }
                Some((slot, name.to_owned(), names, values))
            })
            .collect()
    }

    /// Replace only the design/theme publication of the running plan while preserving all
    /// live state, pending work, and mounted node identities. Refuses any structural change.
    pub fn replace_design_plan(
        &mut self,
        plan: crate::PlanRef,
        links: crate::Links,
        roots: &[SlotId],
    ) -> Result<(), String> {
        // Only retained programs need the previous string indices. The engine
        // keeps the published plan for development tables and future opens.
        let plan = match self.plan.with_design(&plan) {
            Some(alloc::borrow::Cow::Borrowed(_)) => plan,
            Some(alloc::borrow::Cow::Owned(live)) => crate::PlanRef::new(live),
            None => return Err("the app structure changed; reload before editing a token".into()),
        };
        self.republish(plan, links, roots, None)
    }

    /// Commit a checked literal edit on current mounts, including rows
    /// created after the release was prepared.
    pub fn apply_presentation(
        &mut self,
        edit: crate::presentation::literals::Edit,
        links: crate::Links,
        roots: &[SlotId],
    ) -> Result<(), String> {
        if !crate::PlanRef::ptr_eq(&edit.before, &self.plan) {
            return Err("Prepare this edit against the current release.".into());
        }
        self.republish(edit.after, links, roots, Some(&edit.sites))
    }

    fn republish(
        &mut self,
        plan: crate::PlanRef,
        links: crate::Links,
        roots: &[SlotId],
        changed: Option<&std::collections::BTreeSet<u32>>,
    ) -> Result<(), String> {
        use exact_core::style_ir::StylePropId as P;
        let stateful = self.state.as_ref().is_some();
        let next_styles = (SELECT & crate::MOUNTED_STYLE != 0)
            .then(|| crate::baked::mount_operands(&plan, links, stateful));
        let styles = next_styles.as_ref().and_then(Option::as_deref);
        let next_paint = styles.and_then(|s| s.paint());
        // Stateless boots do not keep a Sites table. Their static slot numbers
        // follow the same order as the declaration lookup used by paint.
        let paint_link = next_paint.and_then(|p| p.link_body.map(|link| (p, link)));
        let order = if !stateful || paint_link.is_some() {
            translate::mount_order(&plan, links.regions)
        } else {
            Vec::new()
        };
        let mut mounted_slots = Vec::new();
        let p = &*plan;
        let lower = links.body.lower;
        let run = links.run;
        let changes = BTreeMap::new();
        let mut updates = Vec::new();
        let mut dynamic = Vec::new();
        let mut prepared = BTreeMap::new();
        let mut rows = Vec::new();
        let theme = crate::theme::SessionTheme::of(links.theme, p);
        let datasets = core::cell::OnceCell::new();
        let mut labels = Vec::new();
        #[cfg(exact_positions)]
        let moving = self.state.as_ref().and_then(|s| s.moving_region());
        // Limit the reader to the walk so the turn can reclaim the old projection.
        for (_, slot) in preorder(&self.core.reader(), roots) {
            // Replay moving leaves together so their expressions have an item scope.
            #[cfg(exact_positions)]
            if moving.is_some_and(|(_, _, _, base)| {
                (slot.slot.wrapping_sub(base.first) as usize) < base.values.len()
            }) {
                continue;
            }
            let resolved = self
                .mounted_context(slot)
                .filter(|(id, _)| id.0 != crate::lists::VIEW);
            let (node_id, ctx) = match resolved {
                Some(site) => site,
                None if !stateful && slot.generation == 0 => {
                    let Some(&id) = order.get(slot.slot as usize) else {
                        continue;
                    };
                    (id, None)
                }
                None => continue,
            };
            if next_styles.is_some() {
                mounted_slots.push((slot, node_id));
            }
            let node = p.node(node_id);
            for b_id in node.bindings.iter() {
                let b = p.binding(b_id);
                if let Some(sites) = changed {
                    if !sites.contains(&b_id.0) {
                        continue;
                    }
                } else if b.kind != exact_plan::BindingKind::Style {
                    continue;
                }
                let Some(rule) =
                    crate::rule_of(&b, links.selected_columns::<SELECT>()).or_else(|| {
                        (p.surface == "terminal")
                            .then(|| crate::terminal::lookup(&crate::binding_name(&b)))
                            .flatten()
                    })
                else {
                    continue;
                };
                if let Ok(lit) = crate::code::Scan::default().literal(&p.code_at(b.expr)) {
                    if let Some(translated) = translate::binding::<SELECT>(p, &b, rule, lit, links)
                    {
                        match translated {
                            translate::Binding::Text(text) => labels.push((slot, text)),
                            translate::Binding::Style(id, v)
                            | translate::Binding::Linked(id, v) => {
                                updates.push((
                                    slot,
                                    id,
                                    Some(exact_core::style_ir::StyleOperand::Value(v)),
                                ));
                            }
                            translate::Binding::Clear(id) => {
                                updates.push((slot, id, None));
                            }
                            _ => {}
                        }
                    }
                } else if matches!(rule.style(), Some(P::GRID_COLUMNS | P::DISPLAY))
                    || crate::presentation::rotates(&b)
                    || b.is_style(crate::vocab::StyleId::Filter)
                {
                    // Design edits preserve the mounted choices and their operands.
                    // Replaying a guard here would lose its caller or item scope.
                    continue;
                } else if let (Some(field), Some(eval), Some(state)) =
                    (rule.field(b.written), run, self.state.as_ref())
                {
                    // Handler-free rows retain the result but have no item scope to run again.
                    let cached = crate::regions::computed_field(b.id, field);
                    if let Some((_, value)) =
                        self.row_fields(slot).iter().rfind(|(f, _)| *f == cached)
                    {
                        rows.push((slot, cached, value.clone()));
                        continue;
                    }
                    let body = lower(&p.code_at(b.expr))?;
                    let mut image = Image::<DATA>::new(state, &changes);
                    if let Some(ctx) = ctx {
                        image.context = ctx.clone();
                    }
                    let value = match eval(&body, p, &mut image) {
                        Err(e) if e.refused() && field.unsets_on_refusal() => None,
                        v => Some(v.map_err(|e| format!("binding {}: {e:?}", b_id.0))?),
                    };
                    let style = if SELECT & crate::BOUND_STYLE != 0
                        && matches!(field, Field::Style(..) | Field::HostStyle(_))
                        && self.core.declaration(slot).is_none()
                    {
                        let paint = matches!(field, Field::HostStyle(_));
                        let at = crate::Mounted {
                            node: &node,
                            datasets: &datasets,
                        };
                        let forms = mount::prepare_style(&links, p, &b, paint, at)?;
                        let target = StyleTarget(slot, field, forms, slot.slot + 1, b_id);
                        Some((target, !image.reads.is_empty()))
                    } else {
                        None
                    };
                    let value = match &theme {
                        Some(t) if style.is_none() => value.map(|v| t.themed(p, field, v)),
                        _ => value,
                    };
                    dynamic.push((slot, field, value, style));
                }
            }
        }
        let baked = styles.and_then(|s| s.values());
        let columns = links.selected_columns::<SELECT>();
        let refused = crate::field::RefusedStyle::default();
        let publish_row = crate::field::repeated::<SELECT>(
            p,
            columns,
            styles,
            theme.as_ref(),
            self.state
                .as_ref()
                .and_then(|s| s.region.as_ref()?.descriptions),
            &refused,
        );
        let mounted = &mut self.mounted;
        let mut journal = Vec::new();
        #[cfg(exact_positions)]
        let mut replacement = None;
        self.core
            .turn(|turn| {
                turn.with_baked_styles(baked, |turn| {
                    for (slot, id) in mounted_slots {
                        turn.set_body_paint(
                            slot,
                            next_paint.is_some_and(|paint| paint.reads_body(p, id.0)),
                        )?;
                    }
                    for (slot, text) in labels {
                        turn.set_text(slot, p.str(text))?;
                    }
                    for (slot, prop, val) in updates {
                        turn.set_style_value(slot, prop, val)?;
                    }
                    for (slot, field, value) in rows {
                        publish_row(field, turn, slot, value.as_ref())?;
                    }
                    for (slot, field, val, style) in dynamic {
                        match style {
                            Some((target, subscribed)) => {
                                target.publish(
                                    p,
                                    next_paint,
                                    turn,
                                    val.as_ref(),
                                    &mut journal,
                                    &refused,
                                )?;
                                if subscribed {
                                    prepared.insert((slot, target.4), target.2);
                                }
                            }
                            None => crate::field::publish::<SELECT>(
                                p,
                                columns,
                                field,
                                turn,
                                &mut mounted.names,
                                slot,
                                val.as_ref(),
                                None,
                            )?,
                        }
                    }
                    #[cfg(exact_positions)]
                    if let Some((state, region, kept, _)) = moving {
                        let program = rows::Program::new::<SELECT>(
                            state,
                            kept,
                            region.program::<SELECT>(),
                            region.positions,
                            &publish_row,
                        );
                        let mut image = Image::<DATA>::new(state, &changes);
                        let (change, _) = region
                            .render_whole::<DATA, SELECT>(
                                p,
                                Some(&program),
                                &mut image,
                                &LocalWrites::new(),
                                turn,
                                None,
                                &publish_row,
                            )
                            .map_err(|e| match e {
                                rows::Failure::Fault(f) => f,
                                rows::Failure::Trap(_) => CoreFault::InvalidPlan,
                            })?;
                        replacement = Some(change);
                    }
                    Ok(())
                })
            })
            .map_err(|verdict| {
                refused.get().map_or_else(
                    || format!("replace_design_plan refused: {verdict:?}"),
                    |id| crate::style_refusal(p, id.0),
                )
            })?;
        self.journal.append(&mut journal);
        if let Some((paint, link)) = paint_link {
            link(paint, p, &mut self.core, &order);
        } else if next_styles.is_some() {
            self.core.clear_body_paint();
        }
        self.plan = plan;
        if let Some(styles) = next_styles {
            self.styles = styles;
        }
        if let Some(state) = self.state.as_mut() {
            // Install inactive alternatives too, but only after every write has committed.
            if !prepared.is_empty() {
                for binding in &mut state.graph.bindings {
                    if let Destination::Style(style) = &mut binding.target {
                        if let Some(forms) = prepared.remove(&(style.0, style.4)) {
                            style.2 = forms;
                        }
                    }
                }
            }
            state.theme = theme;
            if let Some(region) = &mut state.region {
                #[cfg(exact_positions)]
                if let Some(change) = replacement {
                    region.install_region(change);
                }
                region.reads.invalidate();
            }
        }
        Ok(())
    }

    /// A visible node must read the failure that is active for this target.
    pub fn failure_read_target(
        &self,
        slots: &[SlotId],
        resource: Option<usize>,
        mutation: Option<usize>,
    ) -> Result<bool, String> {
        let Some(state) = self.state.as_ref() else {
            return Ok(false);
        };
        let p = &*self.plan;
        let target = if let Some(index) = resource {
            self.failed_resource(index).map(|(target, _)| target)
        } else {
            mutation
                .filter(|&index| {
                    DATA && index < p.mutations.len()
                        && state
                            .graph
                            .slots
                            .get(data::mutation_cell(state.mutation_start, index, true))
                            .is_some_and(|s| matches!(s.value, Value::Option(Some(_))))
                })
                .map(FailureTarget::Mutation)
        };
        let Some(target) = target else {
            return Ok(false);
        };
        let changes = BTreeMap::new();
        for &slot in slots {
            let Some((node_id, ctx)) = self.mounted_context(slot) else {
                continue;
            };
            let reads = |uses: &[u32], code| {
                eval_reads_failure::<DATA>(p, state, &changes, ctx, uses, code, target)
            };
            let use_chain = self.component_use_chain(slot);
            let node = p.node(node_id);
            for b in node_bindings(p, &node) {
                if !b.is_prop(crate::vocab::PropId::TestId) && reads(&use_chain, b.expr)? {
                    return Ok(true);
                }
            }
            let (mut cur_node, mut cur_arm) = (node.parent, node.arm);
            let mut active_uses = use_chain.as_slice();
            while cur_node.is_some() || cur_arm.is_some() {
                if let Some(arm_id) = cur_arm {
                    let region_id = p.arm(arm_id).region;
                    if p.is_component_region(region_id) {
                        if let Some((&use_id, rest)) = active_uses.split_last() {
                            let u = p.component_use(exact_plan::ComponentUsesId(use_id));
                            active_uses = rest;
                            cur_node = u.parent;
                            cur_arm = u.arm;
                            continue;
                        }
                        break;
                    }
                    let region = p.region(region_id);
                    if reads(active_uses, region.subject)? {
                        return Ok(true);
                    }
                    cur_node = region.parent;
                    cur_arm = region.arm;
                } else if let Some(parent_id) = cur_node {
                    let parent = p.node(parent_id);
                    cur_node = parent.parent;
                    cur_arm = parent.arm;
                }
            }
        }
        Ok(false)
    }

    /// Enclosing `component_uses` chain (outermost to innermost) encoded in `slot`'s occurrence
    /// address (`:len:u<use_idx>` segments), respecting `slot` caller-context pops (`s<slot_idx>`).
    pub fn component_use_chain(&self, slot: SlotId) -> Vec<u32> {
        let key = self.core.repeated_row(slot).and_then(|row| row.key(0));
        let Some(exact_core::keyed::Scalar::Utf8(address)) = key else {
            return Vec::new();
        };
        let mut chain = Vec::new();
        for ident in exact_core_regions::template::occurrences(address) {
            let index = |prefix: char| {
                let digits = ident.strip_prefix(prefix)?;
                if !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                digits.parse::<u32>().ok()
            };
            if let Some(id) = index('u') {
                chain.push(id);
            } else if let Some(sl) =
                index('s').and_then(|i| self.plan.component_slots.get(i as usize))
            {
                while let Some(top) = chain.pop() {
                    let caller = self.plan.component_use(exact_plan::ComponentUsesId(top));
                    if caller.def == sl.def {
                        break;
                    }
                }
            }
        }
        chain
    }

    /// Encode this session's canonical future-relevant state for exact-state deduplication.
    /// Returns `(visit_map, ticket_map)` normalizing raw visit IDs and tickets to dense indices.
    pub fn canonical_encode(
        &self,
        roots: &[SlotId],
        options: CanonicalPlanOptions,
        out: &mut Vec<u8>,
        opaque: &mut Vec<&'static str>,
        _boundary_violations: &mut Vec<&'static str>,
        work_items: &mut usize,
    ) -> (BTreeMap<u64, u64>, BTreeMap<u64, u64>) {
        fn blob(out: &mut Vec<u8>, bytes: &[u8]) {
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        fn timer(out: &mut Vec<u8>, slot: &timers::TimerSlot) {
            out.push(u8::from(slot.armed));
            if slot.armed {
                out.extend_from_slice(&slot.next_ms.to_bits().to_le_bytes());
            }
        }
        if options.force_opaque_seed {
            opaque.push("Core.seed_opaque");
        }
        out.extend_from_slice(b"EXC1");
        out.extend_from_slice(&self.now_ms.to_bits().to_le_bytes());
        let mut visit_map = BTreeMap::new();
        let mut ticket_map = BTreeMap::new();
        match self.state.as_ref() {
            None => out.push(0),
            Some(state) => {
                out.push(1);
                out.extend_from_slice(&state.settled_ms.to_bits().to_le_bytes());
                let p = &*self.plan;
                let slot_count = p.slots.len();
                out.extend_from_slice(&(slot_count as u64).to_le_bytes());
                if options.quadratic_rescan_seed {
                    for _ in 0..slot_count.max(1) {
                        for _ in 0..slot_count.max(1) {
                            *work_items += 1;
                        }
                    }
                }
                let router_slot = p.router.map(|s| s.0 as usize);
                for i in 0..slot_count {
                    *work_items += 1;
                    if options.omit_first_slot_seed && i == 0 {
                        continue;
                    }
                    if Some(i) == router_slot {
                        continue;
                    }
                    out.extend_from_slice(&(i as u32).to_le_bytes());
                    blob(out, &state.graph.slots[i].value.to_bytes());
                }
                let router = state
                    .routing()
                    .zip(router_slot)
                    .and_then(|((routes, _), slot)| routes.router(&state.graph.slots[slot].value));
                if let Some(router) = router {
                    out.push(1);
                    blob(out, router.tab.as_bytes());
                    if options.include_raw_epoch_seed {
                        out.extend_from_slice(&router.next.to_le_bytes());
                    }
                    out.extend_from_slice(&(router.tabs.len() as u64).to_le_bytes());
                    for tab in &router.tabs {
                        blob(out, tab.name.as_bytes());
                        out.extend_from_slice(&(tab.stack.len() as u64).to_le_bytes());
                        for entry in &tab.stack {
                            let next = visit_map.len() as u64;
                            let mapped = *visit_map.entry(entry.id).or_insert(next);
                            out.extend_from_slice(&mapped.to_le_bytes());
                            blob(out, entry.url.as_bytes());
                            blob(out, entry.fragment.as_bytes());
                        }
                    }
                } else {
                    out.push(0);
                }
                if let Some(data) = state.data.as_ref().filter(|_| DATA) {
                    out.push(1);
                    let res_count = p.resources.len();
                    out.extend_from_slice(&(res_count as u64).to_le_bytes());
                    for i in 0..res_count {
                        *work_items += 1;
                        // The page book encodes its committed prefix, which
                        // already determines the counts in its graph cell.
                        if !options.omit_cached_resources_seed
                            && p.pagination(exact_plan::ResourcesId(i as u32)).is_none()
                        {
                            blob(out, &state.resource_cell(i).to_bytes());
                        }
                        for part in [
                            ResourcePart::Pending,
                            ResourcePart::Failed,
                            ResourcePart::Current,
                        ] {
                            let cell = data.cell(i, part);
                            out.push(u8::from(state.graph.slots[cell].value == Value::Bool(true)));
                        }
                    }
                    let mut_count = p.mutations.len();
                    out.extend_from_slice(&(mut_count as u64).to_le_bytes());
                    for i in 0..mut_count {
                        *work_items += 1;
                        let base = state.mutation_start + i * 2;
                        out.push(u8::from(state.graph.slots[base].value == Value::Bool(true)));
                        out.push(u8::from(matches!(
                            state.graph.slots[base + 1].value,
                            Value::Option(Some(_))
                        )));
                    }
                    ticket_map = data.canonical_encode(options.omit_cached_resources_seed, out);
                } else {
                    out.push(0);
                }
                out.extend_from_slice(&(state.open_modals.len() as u64).to_le_bytes());
                for id in &state.open_modals {
                    blob(out, id.as_bytes());
                }
                out.extend_from_slice(&(state.timers.len() as u64).to_le_bytes());
                for t in &state.timers {
                    timer(out, t);
                }
                if !state.instance_timers.is_empty() {
                    out.extend_from_slice(&(state.instance_timers.len() as u64).to_le_bytes());
                    for ((i, address), t) in &state.instance_timers {
                        out.extend_from_slice(&(*i as u64).to_le_bytes());
                        blob(out, address.as_bytes());
                        timer(out, &t.slot);
                    }
                }
            }
        }
        let reader = self.core.reader();
        for (depth, slot) in preorder(&reader, roots) {
            *work_items += 1;
            out.extend_from_slice(&depth.to_le_bytes());
            let site = self.node_site(slot).map_or(u32::MAX, |id| id.0);
            out.extend_from_slice(&site.to_le_bytes());
            let text = reader
                .get(slot)
                .and_then(|row| row.text.try_string().ok())
                .filter(|s| !s.is_empty());
            out.push(u8::from(text.is_some()));
            if let Some(text) = text {
                blob(out, text.as_bytes());
            }
        }
        (visit_map, ticket_map)
    }
}

/// Seed options passed through [`Session::canonical_encode`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CanonicalPlanOptions {
    pub include_raw_epoch_seed: bool,
    pub omit_first_slot_seed: bool,
    pub omit_cached_resources_seed: bool,
    pub force_opaque_seed: bool,
    pub quadratic_rescan_seed: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FailureTarget {
    Head(usize),
    Tail(usize),
    Mutation(usize),
}

struct FailureObserver<'a, S: Scope> {
    plan: &'a Plan,
    inner: &'a mut S,
    use_chain: &'a [u32],
    target: FailureTarget,
    hit: bool,
    depth: u8,
    remaining: u32,
}

impl<S: Scope> Scope for FailureObserver<'_, S> {
    fn component_prop(
        &mut self,
        plan: &Plan,
        derive: u32,
        pc: usize,
        _depth: usize,
    ) -> Result<Option<Value>, Trap> {
        for idx in (0..self.use_chain.len()).rev() {
            let u = plan.component_use(exact_plan::ComponentUsesId(self.use_chain[idx]));
            let def = plan.component_def(u.def);
            if let Some(offset) = derive.checked_sub(def.props.start) {
                if offset < def.props.len {
                    if let Some(arg_id) = u.args.iter().nth(offset as usize) {
                        let Ok(steps) =
                            exact_core_eval::lower(&plan.code_at(plan.arg(arg_id).expr))
                        else {
                            break;
                        };
                        if self.depth == 64 {
                            return Err(Trap::CallDepth { pc });
                        }
                        let Some(next) = self.remaining.checked_sub(1) else {
                            return Err(Trap::IterationLimit { pc });
                        };
                        self.remaining = next;
                        let saved = self.use_chain;
                        self.use_chain = &saved[..idx];
                        self.depth += 1;
                        let res = exact_core_eval::run(&steps, plan, self);
                        self.depth -= 1;
                        self.use_chain = saved;
                        return res.map(Some);
                    }
                }
            }
        }
        self.inner.component_prop(plan, derive, pc, _depth)
    }
    exact_core_eval::forward_scope!(inner;
        routes, clock, slot, executable, cut, param, index, bound, item,
    );
    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if self.depth == 64 {
            return Err(Trap::CallDepth { pc });
        }
        let Some(row) = self.plan.derives.get(index as usize) else {
            return Err(Trap::Malformed { pc });
        };
        let Some(next) = self.remaining.checked_sub(1) else {
            return Err(Trap::IterationLimit { pc });
        };
        self.remaining = next;
        let Ok(steps) = exact_core_eval::lower(&self.plan.code_at(row.body)) else {
            return self.inner.derive(index, pc);
        };
        self.depth += 1;
        let evaluated = exact_core_eval::run(&steps, self.plan, self);
        self.depth -= 1;
        let val = evaluated?;
        if !row.unsettled {
            return self.inner.derive(index, pc).or(Ok(val));
        }
        Ok(val)
    }
    fn resource(
        &mut self,
        index: u32,
        part: exact_core_eval::ResourcePart,
        pc: usize,
    ) -> Result<Value, Trap> {
        use exact_core_eval::ResourcePart::{Failed, FailedMore, FailureMore};
        self.hit |= match part {
            Failed => self.target == FailureTarget::Head(index as usize),
            FailedMore | FailureMore => self.target == FailureTarget::Tail(index as usize),
            _ => false,
        };
        self.inner.resource(index, part, pc)
    }
    fn resource_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        self.hit |= self.target == FailureTarget::Head(index);
        self.inner.resource_failure(index, pc)
    }
    fn mutation(&mut self, index: usize, failed: bool, pc: usize) -> Result<Value, Trap> {
        self.hit |= failed && self.target == FailureTarget::Mutation(index);
        self.inner.mutation(index, failed, pc)
    }
    fn mutation_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        self.hit |= self.target == FailureTarget::Mutation(index);
        self.inner.mutation_failure(index, pc)
    }
}

fn eval_reads_failure<const DATA: bool>(
    plan: &Plan,
    state: &State,
    changes: &BTreeMap<usize, Value>,
    ctx: Option<&Context<Value>>,
    use_chain: &[u32],
    code: exact_plan::Code,
    target: FailureTarget,
) -> Result<bool, String> {
    let Ok(steps) = exact_core_eval::lower(&plan.code_at(code)) else {
        return Ok(false);
    };
    let mut image = Image::<DATA>::new(state, changes);
    if let Some(ctx) = ctx {
        image.context = ctx.clone();
    }
    let mut obs = FailureObserver {
        plan,
        inner: &mut image,
        use_chain,
        target,
        hit: false,
        depth: 0,
        remaining: 65_536,
    };
    match exact_core_eval::run(&steps, plan, &mut obs) {
        Ok(_) => Ok(obs.hit),
        Err(Trap::CallDepth { .. } | Trap::IterationLimit { .. }) => {
            Err("a failure view exceeds the verifier's derive-read bound".into())
        }
        Err(_) => Ok(false),
    }
}
