//! The graph selects one of two typed value locations per root slot. New
//! payloads travel with the turn until its graph and scene have committed.
use crate::{support, translate};
use alloc::{borrow::ToOwned, boxed::Box, format, string::String, vec, vec::Vec};
use exact_core::demand::bindings::{Binding, Bindings, Candidate, Source};
use exact_core::keyed::instances::{Context, Instances, LocalWrites};
use exact_core::keyed::text::named_except;
use exact_core::keyed::tree::{Siblings, Subscriptions};
use exact_core::scene_names::RegionPosition;

use alloc::collections::{BTreeMap, BTreeSet};
use exact_core::{
    demand::{Expr, RootKind},
    layout_seam::Constraints,
    vm::{text_opcode_table, PlanLoader, VmBudget},
    CoreFault, CoreSession, CoreVerdict, SlotId, Turn,
};
use exact_core_eval::{check_value, Demand, ReadSite, Scope, Step, Trap};
use exact_core_regions::mounted::{Bodies, EventError, Sites};
use exact_plan::{ActionsId, DerivesId, EventKind, Opcode, Plan, SlotsId, StrId, Value};
use support::Field;

mod append;
mod list;
use list::forest::Payload;
pub use list::WindowFeedback;
pub(crate) use list::{WindowReader, Windows};
pub use list::{PLACEMENT_PIXEL, PLACES};
#[cfg(exact_localized)]
mod locale;
mod mount;
mod root_font;
mod selection;
pub use selection::{direct, needs_session, plain_text_root};
mod terminal_reload;
pub use terminal_reload::{is_carryable_root_slot, types_compatible, CarryReport, TerminalCarry};

/// Keep ordinary trims in place. After a burst, stage room for the survivors alone.
fn compact_after_trim(capacity: usize, len: usize) -> bool {
    len == 0 || (capacity > 64 && len * 4 < capacity)
}

pub const MAX_CLOCK: f64 = 9_007_199_254_740_991.;
#[derive(Clone, Copy)]
struct Derived {
    slot: SlotsId,
    alias: Option<Alias>,
}
#[derive(Clone, Copy)]
enum Alias {
    Slot,
    Projection,
}
struct StyleTarget(
    SlotId,
    Field,
    Box<dyn crate::BoundStyle>,
    u32,
    exact_plan::BindingsId,
);
enum Destination {
    Resource(usize),
    Property(SlotId, Field, exact_plan::BindingsId),
    Style(Box<StyleTarget>),
    Derive(SlotsId, exact_plan::TypesId, DerivesId),
}
struct MountedRegion {
    render: crate::RegionRender,
    tree: &'static crate::RegionTree,
    descriptions: Option<&'static crate::DescriptionMargins>,
    kept_links: Option<crate::KeptLinks>,
    #[cfg(not(exact_core_product))]
    hostless_lists: bool,
    uikit: bool,
    live: Instances<Value>,
    position: RegionPosition,
    row_names: core::cell::OnceCell<bool>,
    program: Box<dyn core::any::Any>,
    reads: Subscriptions<Value>,
    /// The kept occurrences, when the region is the root's only content, behind the link
    /// that keeps them.
    rows: Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
    positions: bool,
}
/// A turn's change to the mounted region, installed when the turn commits.
enum RegionChange {
    Unread(LocalWrites<Value>),
    Whole {
        reads: Subscriptions<Value>,
        live: Instances<Value>,
        rows: Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
    },
    Rows(Box<dyn core::any::Any>),
    WithWindows(Box<dyn core::any::Any>),
}
#[derive(Default)]
struct State {
    #[cfg(exact_localized)]
    locale: Option<Box<locale::Device>>,
    geometry: Option<Box<geometry::Samples>>,
    #[cfg(test)]
    force_whole: bool,
    #[cfg(test)]
    disable_selection: bool,
    #[cfg(test)]
    evaluations: usize,
    data: Option<Box<dyn exact_core_data::Book>>,
    baked: BTreeMap<usize, data::Baked>,
    order_members: bool,
    visit_inputs: Option<visits::Reader>,
    schedule: bool,
    mutation_start: usize,
    region: Option<MountedRegion>,
    routes: Option<(MountedRoutes, crate::RouteLinks)>,
    /// The evaluator the product linked; boot refuses a stateful plan without one.
    run: Option<crate::RunLink>,
    theme: Option<crate::theme::SessionTheme>,
    /// The carried columns' link, in a product whose plan sets a carried property.
    columns: Option<&'static crate::ColumnLink>,
    now_ms: f64,
    settled_ms: f64,
    change_key: Option<f64>,
    plan: Option<crate::PlanRef>,
    graph: Bindings<Value, (), Destination>,
    derives: Vec<Option<Derived>>,
    #[cfg(test)]
    alias_cells: Vec<exact_core::demand::CellId>,
    bodies: Bodies,
    patched_bodies: BTreeMap<usize, alloc::rc::Rc<[Step]>>,
    route_guards: Vec<guards::RouteGuardSpec>,
    settled_guard_resources: BTreeSet<usize>,
    open_modals: Vec<String>,
    commands: Vec<(String, Vec<Value>)>,
    dialog_host: Option<crate::AdmissionHost>,
    #[cfg(not(exact_core_product))]
    sent: Option<Box<BTreeMap<u32, (u64, Vec<Value>)>>>,
    last_turn_reset: bool,
    #[cfg(any(exact_host_appkit, exact_key_routes))]
    stopped_key: bool,
    timers: Vec<timers::TimerSlot>,
    /// Each mounted framed instance's own timers (`component_def_timers`).
    instance_timers: timers::Instances,
    split_geometry: Option<exact_core_eval::routes::ViewportGeometry>,
    split_saved_styles: splits::PaneStyleState,
    live_times: Option<Box<crate::live_time::LiveTimes>>,
    /// Kept answers retained across early post-boot turns so account-gated `keep` resources
    /// (e.g. `when account.state == "signed-in"`) hydrate immediately when their gate first opens
    /// (`LLP 1172.009` step 3). `None` when no kept image was supplied at boot (`P9`).
    kept_seed: Option<Box<exact_core_data::kept::KeptImage>>,
    #[cfg(not(exact_core_no_std))]
    action_hook: Option<alloc::rc::Rc<core::cell::RefCell<dyn hooks::ActionHook>>>,
    #[cfg(not(exact_core_no_std))]
    settings: Option<alloc::sync::Arc<dyn hooks::RootSettings>>,
    #[cfg(not(exact_core_no_std))]
    pending_direct_slots: Vec<(SlotsId, Value)>,
    #[cfg(not(exact_core_no_std))]
    geometry_frames: hooks::Geometry,
    #[cfg(not(exact_core_no_std))]
    running_action: core::cell::Cell<Option<u32>>,
    #[cfg(not(exact_core_no_std))]
    last_write_pcs: core::cell::RefCell<Vec<(SlotsId, u64)>>,
}
/// The route link installs the table and its destructor together.
type MountedRoutes = Box<dyn core::borrow::Borrow<exact_core_eval::routes::Routes>>;

impl State {
    fn routing(&self) -> Option<(&exact_core_eval::routes::Routes, crate::RouteLinks)> {
        let (routes, link) = self.routes.as_ref()?;
        Some((routes.as_ref().borrow(), *link))
    }

    // A scalar such as `auto` can name a theme token. Let the publisher look it up.
    fn row_literals<const SELECT: u32>(&self) -> Option<exact_core::keyed::tree::StyleOf<Value>> {
        let plan = self.plan.as_ref()?;
        crate::baked::row_literals::<SELECT>().filter(|_| plan.theme.is_empty())
    }

    fn columns<const SELECT: u32>(&self) -> Option<&'static crate::ColumnLink> {
        if SELECT & crate::CARRIED != 0 {
            self.columns
        } else {
            None
        }
    }
}

/// Only the stateful mount installs a state and its destructor. A static session
/// carries no concrete state through its own destruction or through a reader.
#[derive(Default)]
struct MountedState<const SELECT: u32>(Option<Box<dyn core::any::Any>>);

impl<const SELECT: u32> MountedState<SELECT> {
    fn as_ref(&self) -> Option<&State> {
        if SELECT & crate::STATEFUL == 0 {
            return None;
        }
        let state = self.0.as_deref()?;
        if const { SELECT & crate::ROOT_FONT != 0 } {
            Some(&state.downcast_ref::<root_font::WithFont>()?.0)
        } else {
            state.downcast_ref()
        }
    }
    fn as_mut(&mut self) -> Option<&mut State> {
        Some(self.parts_mut()?.0)
    }
}

pub struct Session<const DATA: bool = true, const SELECT: u32 = { u32::MAX }> {
    core: CoreSession,
    styles: Option<Box<dyn crate::baked::Operands>>,
    /// Shared with whoever else holds it: the session borrows nothing from its caller.
    plan: crate::PlanRef,
    state: MountedState<SELECT>,
    mounted: Sites,
    pending_views: Option<Box<geometry::PendingViews>>,
    journal: Vec<String>,
    now_ms: f64,
}

pub type ActionError = exact_core::vm::action::ActionFault<ActionsId, EventError, Trap>;

mod actions;
use actions::resolve_action_prop;
#[cfg(exact_host_appkit)]
pub use actions::HistoryStep;
mod columns;
mod data;
pub(crate) mod geometry;
mod guards;
#[cfg(not(exact_core_no_std))]
pub mod hooks;
pub(crate) mod visits;
pub use guards::{RouteOps, TabGuardVerdict};
#[cfg(exact_live_reads)]
mod feeds;
pub(crate) mod rows;
pub(crate) mod scheduled;
mod settlement;
mod splits;
pub use geometry::{
    geometry_auxiliary, geometry_bar, geometry_chrome, geometry_hierarchy, geometry_insets,
    geometry_keyboard, geometry_keyboard_guide, geometry_keyboard_tracking, geometry_view,
    reads_resource, GeometryInsets, NativeBand, NativeReport, NativeSnapshot, ReservedRegion,
};
pub use splits::OwnerBlock;
mod timers;
mod turns;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// What the session retains beyond its slots, as text two sessions of the same state
    /// agree on: each binding's reads and its readers, the mounted region's reads and its
    /// kept occurrences with their items, reads and bytes. Development builds only.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn retained(&self) -> String {
        use core::fmt::Write;
        let mut out = String::new();
        let Some(state) = self.state.as_ref() else {
            return out;
        };
        for (i, b) in state.graph.bindings.iter().enumerate() {
            writeln!(out, "binding {i} reads {:?}", b.reads).unwrap();
        }
        for (i, r) in state.graph.readers.iter().enumerate() {
            writeln!(out, "source {i} readers {:?}", r.iter().collect::<Vec<_>>()).unwrap();
        }
        if let Some(region) = &state.region {
            match &region.rows {
                Some((k, rows)) => (k.fns.describe)(rows.as_ref(), &mut out),
                None => writeln!(out, "region reads {:?}", region.reads).unwrap(),
            }
            if let Some(windows) = self.windows() {
                windows.describe(&mut out);
            }
        }
        out
    }
    pub fn style_reader(&self) -> crate::paint::Reader<'_> {
        crate::paint::Reader {
            windows: self.window_reader(),
            core: &self.core,
            plan: &self.plan,
            paint: self.styles.as_ref().and_then(|s| s.paint()),
        }
    }
    /// Read the admitted router through Contract's settled router slot.
    pub fn route(&self) -> Option<(&exact_core_eval::routes::Routes, &Value)> {
        Some((
            self.state.as_ref()?.routing()?.0,
            self.slot(self.plan.router?)?,
        ))
    }
    /// Whether the mounted region's rows are kept one occurrence at a time, and not
    /// rendered whole; `None` without a region.
    #[doc(hidden)]
    pub fn keeps_rows(&self) -> Option<bool> {
        Some(self.state.as_ref()?.region.as_ref()?.rows.is_some())
    }
    /// The fields the mounted region caches for a row, as its last render evaluated them.
    #[doc(hidden)]
    pub fn row_fields(&self, id: SlotId) -> &[(Field, Option<Value>)] {
        let region = self.state.as_ref().and_then(|s| s.region.as_ref());
        region.map_or(&[], |r| self.instances(r, id).fields(id))
    }
    pub fn slot(&self, id: SlotsId) -> Option<&Value> {
        if self.plan.slots.get(id.0 as usize)?.owner.is_some() {
            return None;
        }
        let state = self.state.as_ref()?;
        #[cfg(not(exact_core_no_std))]
        if let Some((_, value)) = state
            .pending_direct_slots
            .iter()
            .find(|(slot, _)| *slot == id)
        {
            return Some(value);
        }
        Some(&state.graph.slots.get(id.0 as usize)?.value)
    }
    pub fn derive(&self, id: DerivesId) -> Option<&Value> {
        let state = self.state.as_ref()?;
        if SELECT & crate::PAGINATED != 0 {
            if let Some(value) = append::committed(&self.plan, state, id) {
                return Some(value);
            }
        }
        Some(&state.graph.slots[state.derives.get(id.0 as usize)?.as_ref()?.slot.0 as usize].value)
    }
    /// Read a repeated declaration and the test name from the same keyed row.
    pub fn display_site(&self, id: SlotId) -> (Option<u32>, Option<&str>) {
        let row = self.core.repeated_row(id);
        let role = self.mounted.names.role(id).or_else(|| row?.text_role());
        let name = role.and_then(|(_, name)| name);
        (row.and_then(|r| r.declaration()), name)
    }
    pub fn role(&self, id: SlotId) -> Option<(bool, Option<&str>)> {
        let role = self
            .mounted
            .names
            .role(id)
            .or_else(|| self.core.repeated_row(id)?.text_role());
        let has_live_time = self
            .state
            .as_ref()
            .and_then(|s| s.live_times.as_deref())
            .is_some_and(|lt| lt.has_text(id));
        match role {
            Some((shown, name)) => Some((shown || has_live_time, name)),
            None if has_live_time => Some((true, None)),
            None => None,
        }
    }
    pub fn journal(&self) -> &[String] {
        &self.journal
    }
    /// Dialog IDs currently opened via `showModal(...)` commands.
    pub fn open_modals(&self) -> Option<&[String]> {
        Some(&self.state.as_ref()?.open_modals)
    }
    /// Belongs to the last committed action, never to the host command queue.
    #[cfg(any(exact_host_appkit, exact_key_routes))]
    pub fn stopped_key(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.stopped_key)
    }
    /// Commands executed by committed actions (`(name, args)`).
    pub fn commands(&self) -> &[(String, Vec<Value>)] {
        self.state.as_ref().map_or(&[], |s| s.commands.as_slice())
    }
    /// Drain pending host commands executed by committed actions.
    pub fn drain_commands(&mut self) -> Vec<(String, Vec<Value>)> {
        self.state
            .as_mut()
            .map_or_else(Vec::new, |s| core::mem::take(&mut s.commands))
    }
    /// Drain commands whose names match `pred` in one single ordered pass, leaving all
    /// other queued commands untouched (`LLP 1258.001` D3).
    pub fn drain_matching_commands(
        &mut self,
        mut pred: impl FnMut(&str) -> bool,
    ) -> Vec<(String, Vec<Value>)> {
        self.drain_command_overloads(|name, _| pred(name))
    }
    /// An element reveal and a virtual list seek share a command name, but
    /// belong to different consumers. Keep the order of both subsequences.
    pub fn drain_command_overloads(
        &mut self,
        mut pred: impl FnMut(&str, usize) -> bool,
    ) -> Vec<(String, Vec<Value>)> {
        let Some(state) = self.state.as_mut() else {
            return Vec::new();
        };
        state
            .commands
            .extract_if(.., |(name, args)| pred(name, args.len()))
            .collect()
    }

    /// Re-prepend previously drained host commands ahead of any commands enqueued later.
    pub fn restore_commands(&mut self, mut prior: Vec<(String, Vec<Value>)>) {
        if let Some(state) = self.state.as_mut() {
            prior.append(&mut state.commands);
            state.commands = prior;
        }
    }
    /// Drain only pending host commands matching `target`, preserving all other commands
    /// (such as `close`) for the host to consume.
    pub fn drain_named_commands(&mut self, target: &str) -> Vec<Vec<Value>> {
        self.drain_matching_commands(|name| name == target)
            .into_iter()
            .map(|(_, args)| args)
            .collect()
    }
    /// Drop uncollected launches before the next continuation can add its own.
    pub fn discard_launches(&mut self) {
        use crate::{host_facts::NATIVE_SHARE, ANDROID_URL_BRIDGE, HOST_COMMANDS};
        if const { SELECT & HOST_COMMANDS != 0 && (ANDROID_URL_BRIDGE || NATIVE_SHARE) } {
            if let Some(state) = self.state.as_mut() {
                state.commands.retain(|(name, args)| {
                    !(name == "openURL" && args.len() == 1 || NATIVE_SHARE && name == "share")
                });
            }
        }
    }
    /// Refuse `showModal` / `close` commands whose target is absent or not a dialog/popover.
    pub fn select_dialog_commands(&mut self, links: &crate::Links) {
        if let Some(state) = self.state.as_mut() {
            state.dialog_host = Some(links.admission_host());
        }
    }
    /// Whether the last turn or its mutation continuations reset the router (LLP 1212.000 D4).
    pub fn take_did_reset(&mut self) -> bool {
        self.state
            .as_mut()
            .is_some_and(|s| core::mem::take(&mut s.last_turn_reset))
    }
    /// Evaluate `route_guards` against `router` across ALL visits on ALL retained tabs
    /// (`LLP 1212.000` D4, `LLP 1212.001` D1/D2).
    pub fn check_guards_all_tabs(
        &self,
        router: &exact_core_eval::routes::Router,
    ) -> TabGuardVerdict {
        let Some(state) = self.state.as_ref() else {
            return TabGuardVerdict::Allow;
        };
        let empty = BTreeMap::new();
        guards::check_all_tabs::<DATA>(
            &self.plan,
            state,
            &empty,
            &state.settled_guard_resources,
            router,
        )
    }
    /// Update or clear a replaced image box's host-reported natural size in points.
    pub fn set_intrinsic_size(
        &mut self,
        id: SlotId,
        size: Option<(f32, f32)>,
    ) -> Result<(), exact_core::CoreVerdict> {
        self.set_intrinsic_sizes([(id, size)])
    }

    /// Apply the host's measurements together so layout sees one complete batch.
    pub fn set_intrinsic_sizes(
        &mut self,
        sizes: impl IntoIterator<Item = (SlotId, Option<(f32, f32)>)>,
    ) -> Result<(), exact_core::CoreVerdict> {
        self.core.turn(|turn| {
            for (slot, size) in sizes {
                turn.set_intrinsic_size(slot, size)?;
            }
            Ok(())
        })
    }
    /// Cover or uncover native route headers in layout without mutating authored styles.
    pub fn set_covered_headers(
        &mut self,
        leaving: &[SlotId],
        entering: &[SlotId],
    ) -> Result<(), exact_core::CoreVerdict> {
        self.set_navigation_coverage(leaving, entering, core::iter::empty())
            .map(|_| ())
    }
    /// Close an open modal dialog by `id` (for host-driven Escape / backdrop dismiss).
    pub fn close_modal(&mut self, id: &str) -> bool {
        let Some(state) = self.state.as_mut() else {
            return false;
        };
        let before = state.open_modals.len();
        state.open_modals.retain(|m| m != id);
        state.open_modals.len() != before
    }
    fn position(&self) -> Option<RegionPosition> {
        Some(self.state.as_ref()?.region.as_ref()?.position)
    }
    pub fn target(&self, name: &str) -> Option<SlotId> {
        self.mounted.names.target(&self.core, self.position(), name)
    }
    pub fn for_each_test_identifier(&self, mut f: impl FnMut(SlotId, &str)) {
        for (id, name, _) in self.mounted.names.iter() {
            f(id, name);
        }
        if let Some(region) = self.position() {
            let skip = self.unnamed_windows();
            let omit = |id| {
                SELECT & crate::WINDOWS != 0 && skip.is_some_and(|w| w.total_count(id).is_some())
            };
            for (id, name, _) in named_except(&self.core, region.parent, omit) {
                f(id, name);
            }
        }
    }
    pub fn handler(&self, target: SlotId, kind: EventKind) -> Option<ActionsId> {
        self.handler_row(target, kind).map(|h| h.action)
    }

    pub fn handler_row(&self, target: SlotId, kind: EventKind) -> Option<exact_plan::HandlersRow> {
        let site = self
            .occurrence(target)
            .map(|(id, _)| exact_plan::NodesId(*id))
            .or_else(|| self.core.declaration(target).map(exact_plan::NodesId));
        self.mounted.handler(&self.plan, target, site, kind).ok()
    }
    /// Return the authored plan node ID mounted at `slot`, whether static or inside a region.
    pub fn node_site(&self, slot: SlotId) -> Option<exact_plan::NodesId> {
        self.occurrence(slot)
            .map(|(id, _)| exact_plan::NodesId(*id))
            .or_else(|| self.mounted.node(slot))
            .or_else(|| self.core.declaration(slot).map(exact_plan::NodesId))
    }

    fn occurrence(&self, id: SlotId) -> Option<&(u32, Context<Value>)> {
        let r = self.state.as_ref()?.region.as_ref()?;
        let key = self.core.repeated_row(id)?.key(0)?;
        let exact_core::keyed::Scalar::Utf8(key) = key else {
            return None;
        };
        self.instances(r, id).site(key)
    }
    fn instances<'a>(&'a self, region: &'a MountedRegion, id: SlotId) -> &'a Instances<Value> {
        self.windows()
            .and_then(|windows| windows.instances(&self.core, id))
            .unwrap_or(&region.live)
    }
    pub fn dispatch(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
    ) -> Result<(), ActionError> {
        self.dispatch_at(target, kind, payload, None)
            .map(drop)
            .map_err(|e| match e {
                ActionError::Event(EventError::Argument(trap)) => ActionError::Trap(trap),
                other => other,
            })
    }
    /// Sample live time for this delivery and return the root slots its commit changed.
    pub fn dispatch_at(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.dispatch_input(target, kind, payload, now, None, false)
    }

    /// A value captured while the editor still had marked text.
    pub fn dispatch_marked(
        &mut self,
        target: SlotId,
        value: Value,
        now: Option<f64>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.dispatch_input(target, EventKind::Input, Some(value), now, None, true)
    }

    fn dispatch_input(
        &mut self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
        now: Option<f64>,
        mouse: Option<&dyn Fn() -> Value>,
        composing: bool,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        self.sampled(now, missing, |s| {
            // Only the resolved action determines whether it takes a trailing record.
            let input = payload.is_some() && matches!(kind, EventKind::Input | EventKind::Change);
            let (action, mut args, context) = if kind == EventKind::Press {
                s.press_invocation(target, || payload.or_else(|| mouse.map(|read| read())))?
            } else {
                s.invocation(target, kind, payload)?
            };
            if input && args.len() + 1 == s.plan.action(action).params.len as usize {
                if let Some(value) = args.last().filter(|v| v.is_str()) {
                    // A full value alone supplies neither a caret nor an insertion.
                    args.push(crate::input_record(
                        value,
                        false,
                        [0, 0],
                        "none",
                        "",
                        None,
                        composing,
                    ));
                }
            }
            s.invoke(action, &args, context, |_, _| Ok(()))
        })
    }

    /// Run one turn at the sampled live time; a refused turn keeps the earlier time.
    fn sampled<T>(
        &mut self,
        now: Option<f64>,
        missing: ActionError,
        turn: impl FnOnce(&mut Self) -> Result<T, ActionError>,
    ) -> Result<T, ActionError> {
        let old = self.now_ms;
        let sampled = now.filter(|t| (old..=MAX_CLOCK).contains(t)).unwrap_or(old);
        self.state.as_mut().ok_or(missing)?.now_ms = sampled;
        let result = turn(self);
        if result.is_ok() {
            self.now_ms = sampled;
        } else {
            self.state.as_mut().unwrap().now_ms = old;
        }
        result
    }
    fn invocation(
        &self,
        target: SlotId,
        kind: EventKind,
        payload: Option<Value>,
    ) -> Result<(ActionsId, Vec<Value>, Context<Value>), ActionError> {
        let state = self
            .state
            .as_ref()
            .ok_or(ActionError::Event(EventError::UnknownTarget(target)))?;
        let changes = BTreeMap::new();
        let mut snapshot = Image::<DATA>::new(state, &changes);
        let site = self
            .occurrence(target)
            .map(|(id, f)| {
                snapshot.context = f.clone();
                exact_plan::NodesId(*id)
            })
            .or_else(|| self.core.declaration(target).map(exact_plan::NodesId));
        let (action, args) = self
            .mounted
            .invocation(
                &self.plan,
                target,
                site,
                kind,
                payload,
                &mut snapshot,
                state.run,
            )
            .map_err(ActionError::Event)?;
        let (action, args) = resolve_action_prop(&self.plan, &mut snapshot, action, args)?;
        Ok((action, args, snapshot.context))
    }

    /// The session clock, in milliseconds.
    pub fn now(&self) -> f64 {
        self.now_ms
    }
    /// Set the explicit arrival key inherited by any `change(...)` timer opened during the
    /// current turn.
    pub fn set_change_key(&mut self, key: Option<f64>) {
        if let Some(state) = self.state.as_mut() {
            state.change_key = key;
        }
    }
    /// Reschedule a repeating live timer or polled source after a live completion sample.
    pub fn reschedule_live_due(&mut self, due: crate::Due, nominal: f64, done: f64, cutoff: f64) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match due {
            crate::Due::Poll(index) if DATA => {
                if let Some(data) = state.data.as_mut() {
                    data.reschedule_poll(index, nominal, done, cutoff);
                }
            }
            crate::Due::Timer(index) => {
                let row = &self.plan.timers[index];
                if index >= state.timers.len() {
                    // Every instance of the row that fired live at `nominal` takes this sample.
                    for (_, t) in (state.instance_timers.iter_mut())
                        .filter(|((i, _), t)| *i == index && t.fired == Some(nominal))
                    {
                        t.fired = None;
                        timers::reschedule_live(row, &mut t.slot, nominal, done, cutoff);
                    }
                } else if let Some(slot) = state.timers.get_mut(index) {
                    timers::reschedule_live(row, slot, nominal, done, cutoff);
                }
            }
            _ => {}
        }
    }
    /// Advance the session clock. Schedulers run current-time work through the data book.
    pub fn advance(&mut self, delta: f64) -> Result<(), ActionError> {
        if !delta.is_finite() {
            return Err(ActionError::NonFiniteClock);
        }
        let now = self.now_ms + delta.max(0.);
        if now > MAX_CLOCK {
            return Err(ActionError::ClockOutOfRange);
        }
        self.now_ms = now;
        if let Some(state) = self.state.as_mut() {
            state.now_ms = now;
        }
        Ok(())
    }

    /// Apply a host's next router value to the already mounted document, at the live time
    /// sampled when the turn began.
    pub fn set_route(&mut self, value: Value, now: Option<f64>) -> Result<(), ActionError> {
        let slot = self.plan.router.ok_or(ActionError::MissingRouter)?;
        self.sampled(now, ActionError::MissingRouter, |s| {
            s.settle(
                &Context::default(),
                |_, _| {
                    Ok(ActionIntents {
                        writes: vec![(slot, value)],
                        ..ActionIntents::default()
                    })
                },
                |_, _| Ok(()),
            )
            .map(drop)
        })
    }
}

impl MountedRegion {
    fn windows(&self) -> Option<&Windows> {
        self.program.downcast_ref::<Payload>().map(|p| &p.windows)
    }

    fn program<const SELECT: u32>(&self) -> &dyn core::any::Any {
        if const { SELECT & crate::WINDOWS != 0 } {
            if let Some(payload) = self.program.downcast_ref::<Payload>() {
                return payload.program.as_ref();
            }
        }
        self.program.as_ref()
    }

    /// Mount and replay must choose the same renderer for a keyed region.
    #[allow(clippy::too_many_arguments)]
    fn whole<const DATA: bool>(
        p: &Plan,
        render: crate::RegionRender,
        source: &dyn core::any::Any,
        program: Option<&rows::Program<'_>>,
        keyed: Option<u32>,
        image: &mut Image<'_, DATA>,
        previous: &Instances<Value>,
        locals: &LocalWrites<Value>,
    ) -> Result<
        (
            Vec<exact_core::keyed::tree::Node<Value>>,
            Instances<Value>,
            Option<(crate::KeptLinks, Box<dyn core::any::Any>)>,
        ),
        Trap,
    > {
        if let Some((program, region)) = program.zip(keyed) {
            let mut live = Instances::default();
            let (nodes, rows) =
                (program.links.fns.whole)(program, p, region, image, previous, locals, &mut live)?;
            return Ok((nodes, live, Some((program.links, rows))));
        }
        let mut borrowed = program.and_then(|p| p.hook).map(rows::WindowHook::borrow);
        let mut hook = borrowed
            .as_mut()
            .map(|s| &mut **s as &mut dyn exact_core_regions::template::Sole);
        let (nodes, live) = render(source, p, image, previous, locals, &mut hook)?;
        Ok((nodes, live, None))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_whole<const DATA: bool, const SELECT: u32>(
        &self,
        plan: &Plan,
        program: Option<&rows::Program<'_>>,
        image: &mut Image<'_, DATA>,
        writes: &LocalWrites<Value>,
        turn: &mut Turn<'_>,
        sites: Option<&core::cell::RefCell<list::forest::Sites<'_>>>,
        publish: &crate::Repeated<'_>,
    ) -> Result<(RegionChange, usize), rows::Failure> {
        #[cfg(exact_positions)]
        turn.retire_positions();
        let keyed = program
            .filter(|_| self.rows.is_some())
            .and_then(|p| (p.links.rows)(p.program));
        let (nodes, mut live, kept) = Self::whole(
            plan,
            self.render,
            self.program::<SELECT>(),
            program,
            keyed,
            image,
            &self.live,
            writes,
        )?;
        turn.table_work().count(|count| {
            count.rows_rendered += nodes.len() as u64;
            count.bindings_run += rendered_fields(&nodes);
        });
        #[cfg(test)]
        let rendered = work_tests::subtree_size(&nodes);
        #[cfg(not(test))]
        let rendered = 0;
        if let Some(sites) = sites.filter(|_| SELECT & crate::WINDOWS != 0) {
            sites.borrow_mut().place(
                turn,
                self.position.parent,
                nodes,
                &self.live,
                &mut live,
                image.siblings.as_deref(),
            )?;
        } else {
            (self.tree.reconcile)(
                turn,
                self.position.parent,
                nodes,
                &self.live,
                &mut live,
                image.siblings.as_deref(),
                publish,
                image.state.row_literals::<SELECT>(),
            )?;
        }
        let rows = kept.map(|(links, mut rows)| {
            (links.fns.placed)(rows.as_mut(), turn, self.position.parent);
            (links, rows)
        });
        Ok((
            RegionChange::Whole {
                reads: Subscriptions::new(core::mem::take(&mut image.reads), image.siblings.take()),
                live,
                rows,
            },
            rendered,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_windows<const DATA: bool, const SELECT: u32>(
        &self,
        plan: &Plan,
        base: rows::Program<'_>,
        image: &mut Image<'_, DATA>,
        writes: &LocalWrites<Value>,
        turn: &mut Turn<'_>,
        sites: core::cell::RefCell<list::forest::Sites<'_>>,
        change: &mut Option<RegionChange>,
        mut whole: bool,
    ) -> Result<(list::forest::Changes, usize), rows::Failure> {
        let mut asked = writes.clone();
        let mut rendered = 0;
        loop {
            let mut ready = sites
                .borrow_mut()
                .ready(whole, plan, turn, image, change.as_ref())?;
            ready.openings.retain(|site, _| !asked.contains_key(site));
            if ready.openings.is_empty() {
                return Ok((sites.into_inner().stage_ready(ready, turn)?, rendered));
            }
            asked.append(&mut ready.openings);
            sites.borrow_mut().preserve(ready);
            let program = rows::Program {
                hook: Some(&sites),
                ..base
            };
            let (outer, count) = self.render_whole::<DATA, SELECT>(
                plan,
                Some(&program),
                image,
                &asked,
                turn,
                Some(&sites),
                program.publish,
            )?;
            *change = Some(outer);
            rendered += count;
            whole = true;
        }
    }

    fn install_region(&mut self, change: RegionChange) {
        match change {
            RegionChange::Unread(writes) => self.live.install_unread(writes),
            RegionChange::Whole { reads, live, rows } => {
                self.reads = reads;
                self.live = live;
                self.rows = rows;
            }
            RegionChange::Rows(patch) => {
                let (kept, rows) = self.rows.as_mut().expect("kept region");
                (kept.fns.install)(rows.as_mut(), patch, &mut self.live);
            }
            RegionChange::WithWindows(_) => unreachable!("outer region change"),
        }
    }
}

struct PreparedEffects {
    commands: Vec<(String, Vec<Value>)>,
    timer_updates: Vec<timers::TimerUpdate>,
    instance_timers: Option<timers::Instances>,
    live_times: Option<Box<crate::live_time::LiveTimes>>,
}
struct Prepared {
    candidate: Candidate<Value>,
    region_reads: Option<RegionChange>,
    names: exact_core::scene_names::Names,
    #[cfg_attr(not(test), allow(dead_code))]
    runs: usize,
    lines: Vec<String>,
    work: Option<Box<dyn core::any::Any>>,
    effects: Option<Box<PreparedEffects>>,
}

#[derive(Default)]
struct ActionIntents {
    #[cfg(any(not(exact_core_product), exact_list_selection))]
    boot_questions: BTreeMap<usize, exact_core_data::Question>,
    #[cfg(exact_localized)]
    locale_override: Option<bool>,
    writes: Vec<(SlotsId, Value)>,
    journal: Vec<String>,
    demands: BTreeMap<usize, Demand>,
    sends: Vec<exact_core_data::Send>,
    commands: Vec<(String, Vec<Value>)>,
    head: Option<usize>,
    did_reset: bool,
}
fn install<const DATA: bool, const SELECT: u32>(
    state: &mut State,
    sites: &mut Sites,
    journal: &mut Vec<String>,
    prepared: Prepared,
) {
    state.settled_ms = state.now_ms;
    #[cfg(test)]
    {
        state.evaluations += prepared.runs;
    }
    sites.names = prepared.names;
    journal.extend(prepared.lines);
    let (commands, timer_updates, instance_timers, live_times) = match prepared.effects {
        Some(effects) => (
            effects.commands,
            effects.timer_updates,
            effects.instance_timers,
            effects.live_times,
        ),
        None => (Vec::new(), Vec::new(), None, None),
    };
    #[cfg(any(exact_host_appkit, exact_key_routes))]
    {
        state.stopped_key = false;
    }
    for (name, args) in commands {
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        if name == "stopPropagation" {
            state.stopped_key = true;
            continue;
        }
        if matches!(name.as_str(), "showModal" | "close") {
            if let Some(id) = args.first().and_then(Value::as_str) {
                state.open_modals.retain(|existing| existing != id);
                if name == "showModal" {
                    state.open_modals.push(id.to_owned());
                }
            }
        }
        state.commands.push((name, args));
    }
    if DATA && !state.baked.is_empty() {
        let changes = &prepared.candidate.changes;
        state.baked.retain(|_, b| !changes.contains_key(&b.cell));
    }
    prepared.candidate.install(&mut state.graph);
    if const { SELECT & crate::TIMERS != 0 } && !timer_updates.is_empty() {
        timers::apply(&mut state.timers, timer_updates);
    }
    if let Some(instance_timers) = instance_timers {
        state.instance_timers = instance_timers;
    }
    if let (true, Some(work)) = (DATA, prepared.work) {
        state
            .data
            .as_mut()
            .expect("prepared resource work")
            .install(work, state.now_ms);
    }
    if let (true, Some(data)) = (DATA, &mut state.data) {
        data.settled_failures();
    }
    let mut region_reads = prepared.region_reads;
    if const { SELECT & crate::WINDOWS != 0 } {
        if let Some(RegionChange::WithWindows(change)) = region_reads {
            let (outer, change) = *change
                .downcast::<(Option<RegionChange>, list::forest::Changes)>()
                .expect("window changes");
            let payload = state
                .region
                .as_mut()
                .unwrap()
                .program
                .downcast_mut::<Payload>()
                .expect("mounted windows");
            change.install(&mut payload.windows);
            region_reads = outer;
        }
    }
    if let Some(change) = region_reads {
        state
            .region
            .as_mut()
            .expect("mounted region")
            .install_region(change);
    }
    if let Some(live_times) = live_times {
        state.live_times = Some(live_times);
    }
}

/// The instances of the mounted region and of each of its windows, as `change` leaves
/// them, or as they stand.
fn instance_lives<'a, const SELECT: u32>(
    state: &'a State,
    change: Option<&'a RegionChange>,
) -> Vec<&'a Instances<Value>> {
    let Some(region) = state.region.as_ref() else {
        return Vec::new();
    };
    let (outer, windows) = match change {
        Some(RegionChange::WithWindows(change)) if const { SELECT & crate::WINDOWS != 0 } => {
            let (outer, windows) = change
                .downcast_ref::<(Option<RegionChange>, list::forest::Changes)>()
                .expect("window changes");
            (outer.as_ref(), Some(windows))
        }
        other => (other, None),
    };
    let mut live = vec![match outer {
        Some(RegionChange::Whole { live, .. }) => live,
        Some(RegionChange::Rows(patch)) => (region.rows.as_ref())
            .and_then(|(kept, _)| (kept.fns.staged)(patch.as_ref()))
            .unwrap_or(&region.live),
        _ => &region.live,
    }];
    if const { SELECT & crate::WINDOWS != 0 } {
        if let Some(lists) = region.windows() {
            live.extend(lists.lives(windows));
        }
    }
    live
}

/// Arm each mounted framed instance's timers at boot, as [`timers::init`] arms the root's.
fn boot_instance_timers<const DATA: bool, const SELECT: u32>(
    plan: &Plan,
    state: &mut State,
    questions: &BTreeMap<usize, exact_core_data::Question>,
) -> Result<(), ActionError> {
    if const { SELECT & crate::TIMERS == 0 } || plan.component_def_timers.is_empty() {
        return Ok(());
    }
    let lives = instance_lives::<SELECT>(state, None);
    let changes = BTreeMap::new();
    let none = LocalWrites::new();
    let now = state.now_ms;
    let armed =
        timers::reconcile::<DATA>(plan, state, &lives, &changes, &none, Some(questions), now)?;
    state.instance_timers = armed;
    Ok(())
}

struct Image<'a, const DATA: bool, const SELECT: u32 = 0> {
    turn: ActionIntents,
    context: Context<Value>,
    state: &'a State,
    siblings: Option<Box<Siblings<Value>>>,
    deriving: u32,
    selecting: bool,
    questions: Option<&'a BTreeMap<usize, exact_core_data::Question>>,
    changes: &'a BTreeMap<usize, Value>,
    reads: BTreeSet<usize>,
    params: &'a [Value],
    allowed: Option<(&'a Plan, exact_plan::WritesRange)>,
    /// Number of nested calls through component bindings.
    call_depth: u8,
}
impl<'a, const DATA: bool, const SELECT: u32> Image<'a, DATA, SELECT> {
    fn new(state: &'a State, changes: &'a BTreeMap<usize, Value>) -> Self {
        Self {
            state,
            context: Default::default(),
            siblings: None,
            deriving: u32::MAX,
            selecting: false,
            questions: None,
            turn: Default::default(),
            changes,
            reads: BTreeSet::new(),
            params: &[],
            allowed: None,
            call_depth: 0,
        }
    }
    fn read_cell(&mut self, cell: usize, pc: usize) -> Result<Value, Trap> {
        self.state
            .graph
            .read(cell, self.changes, &mut self.reads)
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }
}
impl<const DATA: bool, const SELECT: u32> Scope for Image<'_, DATA, SELECT> {
    fn slot_changes(&self) -> Option<exact_core_eval::SlotChanges<'_>> {
        #[cfg(test)]
        if self.state.disable_selection {
            return None;
        }
        // A scroll can mount rows against a direct write before it settles.
        #[cfg(not(exact_core_no_std))]
        if !self.state.pending_direct_slots.is_empty() {
            return None;
        }
        self.selecting
            .then_some((&self.state.graph.slots, self.changes))
    }

    fn siblings(&mut self) -> Option<(&mut Siblings<Value>, &mut BTreeSet<usize>)> {
        Some((self.siblings.as_deref_mut()?, &mut self.reads))
    }
    fn note_route_reset(&mut self) {
        self.turn.did_reset = true;
    }
    #[cfg(not(exact_core_no_std))]
    fn geometry(
        &mut self,
        op: exact_plan::Stdlib,
        args: &[Value],
        pc: usize,
    ) -> Result<Value, Trap> {
        if let Some(parts) = &mut self.siblings {
            parts.invalidate();
        }
        self.state.geometry_frames.read(op, args, pc)
    }
    fn reads(&mut self) -> Option<&mut BTreeSet<usize>> {
        Some(&mut self.reads)
    }
    fn component_prop(
        &mut self,
        _plan: &Plan,
        derive: u32,
        _pc: usize,
        _depth: usize,
    ) -> Result<Option<Value>, Trap> {
        Ok(self.context.component_prop(derive).cloned())
    }
    fn mutation(&mut self, index: usize, failed: bool, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Ok(Value::Bool(false));
        }
        if failed {
            return Ok(Value::Bool(matches!(
                self.mutation_failure(index, pc)?,
                Value::Option(Some(_))
            )));
        }
        let cell = data::mutation_cell(self.state.mutation_start, index, false);
        self.read_cell(cell, pc)
    }

    fn resource_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let cell = self
            .state
            .failure_cell(index)
            .ok_or(Trap::Malformed { pc })?;
        self.read_cell(cell, pc)
    }

    fn mutation_failure(&mut self, index: usize, pc: usize) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let cell = data::mutation_cell(self.state.mutation_start, index, true);
        self.read_cell(cell, pc)
    }

    fn send(
        &mut self,
        index: usize,
        source: StrId,
        args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        if !DATA
            || self.state.data.is_none()
            || !self.allowed.is_some_and(|(plan, writes)| {
                let slot = plan.mutations[index].slot;
                writes.iter().any(|id| plan.write(id).slot == slot)
            })
        {
            return Err(Trap::Malformed { pc });
        }
        self.turn.sends.push(exact_core_data::Send {
            pc,
            index,
            source,
            args,
        });
        Ok(())
    }
    fn call_action_prop(
        &mut self,
        prop: ActionsId,
        args: Vec<Value>,
        pc: usize,
    ) -> Result<(), Trap> {
        if const { SELECT & crate::COMPONENTS == 0 } {
            return Err(Trap::Malformed { pc });
        }
        let (plan, _) = self.allowed.ok_or(Trap::Malformed { pc })?;
        if self.call_depth >= 16 {
            return Err(Trap::CallDepth { pc });
        }
        let mut callee = Image::<DATA, SELECT>::new(self.state, self.changes);
        callee.questions = self.questions;
        callee.context = self.context.clone();
        let trap = |error| match error {
            ActionError::Trap(t) | ActionError::Event(EventError::Argument(t)) => t,
            _ => Trap::Malformed { pc },
        };
        // Each resolved frame encloses this one. The same turn can settle
        // every local through the original caller’s frame chain.
        callee.turn = core::mem::take(&mut self.turn);
        callee.call_depth = self.call_depth + 1;
        let (action, args) = resolve_action_prop(plan, &mut callee, prop, args).map_err(trap)?;
        let call = actions::Call::new(plan, action, &args).map_err(trap)?;
        callee.evaluate(plan, call).map_err(trap)?;
        self.turn = callee.turn;
        Ok(())
    }
    fn command(&mut self, name: StrId, args: Vec<Value>, pc: usize) -> Result<(), Trap> {
        let Some((plan, _)) = self.allowed else {
            return Err(Trap::Malformed { pc });
        };
        #[cfg(exact_localized)]
        if plan.str(name) == "setLocale" {
            let device = self.state.locale.as_ref().ok_or(Trap::Malformed { pc })?;
            self.turn.locale_override =
                Some(device.command(plan, &args, pc, &mut self.turn.writes)?);
            return Ok(());
        }
        self.turn.commands.push((plan.str(name).to_owned(), args));
        Ok(())
    }
    fn demand(&mut self, index: usize, demand: Demand, pc: usize) -> Result<(), Trap> {
        if !DATA || self.allowed.is_none() {
            return Err(Trap::Malformed { pc });
        }
        self.turn
            .demands
            .entry(index)
            .and_modify(|d| *d = d.merge(demand))
            .or_insert(demand);
        Ok(())
    }
    fn refuse(&mut self, intent: &str, message: &str) {
        if let Some(parts) = &mut self.siblings {
            parts.invalidate();
        }
        self.turn
            .journal
            .push(format!("router {intent} refused: {message}"));
    }
    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        self.params
            .get(index as usize)
            .cloned()
            .ok_or(Trap::BadParam { pc, index })
    }
    fn store(&mut self, slot: SlotsId, value: Value, pc: usize) -> Result<(), Trap> {
        if !self
            .allowed
            .is_some_and(|(p, range)| range.iter().any(|id| p.write(id).slot == slot))
        {
            return Err(Trap::WriteNotDeclared { pc, slot: slot.0 });
        }
        if self.state.graph.slots[slot.0 as usize].cell.is_none()
            && self.context.owner_slot(slot.0).is_none()
        {
            return Err(Trap::BadScope { pc, depth: 0 });
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(action) = self.state.running_action.get() {
            self.state
                .last_write_pcs
                .borrow_mut()
                .push((slot, (u64::from(action) << 32) | pc as u64));
        }
        self.turn.writes.push((slot, value));
        Ok(())
    }
    fn clock(&mut self) -> Option<f64> {
        self.reads.insert(self.state.graph.clock_source());
        Some(self.state.now_ms)
    }
    fn routes(&self) -> Option<&exact_core_eval::routes::Routes> {
        Some(self.state.routing()?.0)
    }
    fn slot(&mut self, id: SlotsId, pc: usize) -> Result<Value, Trap> {
        let graph = &self.state.graph;
        let index = id.0 as usize;
        if graph.slots.get(index).is_some_and(|s| s.cell.is_none()) {
            // The image holds a context for actions and their arguments.
            // Render scopes record their local reads before delegating here.
            return self
                .context
                .owner_slot(id.0)
                .map(|(_, v)| v.clone())
                .ok_or(Trap::BadScope { pc, depth: 0 });
        }
        let value = self.read_cell(index, pc)?;
        #[cfg(not(exact_core_no_std))]
        if !self.changes.contains_key(&index) {
            if let Some((_, direct)) = self
                .state
                .pending_direct_slots
                .iter()
                .find(|(slot, _)| *slot == id)
            {
                return Ok(direct.clone());
            }
        }
        Ok(value)
    }
    exact_core_eval::context_reads!();
    fn executable(&self, id: u32) -> Option<alloc::rc::Rc<[Step]>> {
        let plan = self.state.plan.as_deref()?;
        let row = plan.unsettled_body(id)?;
        self.state.bodies.resolve(plan, row.body).ok()
    }
    fn derive(&mut self, i: u32, pc: usize) -> Result<Value, Trap> {
        let derived = self
            .state
            .derives
            .get(i as usize)
            .and_then(Option::as_ref)
            .ok_or(Trap::Malformed { pc })?;
        if i > self.deriving && derived.alias.is_some() {
            // The graph reserves a source per derive. An alias uses its original
            // slot, leaving the last reserved source free to record this wait.
            self.reads.insert(self.state.graph.clock_source() - 1);
        }
        if DATA && matches!(derived.alias, Some(Alias::Projection)) {
            let cell = derived.slot.0 as usize;
            if let Some(value) = self
                .state
                .data
                .as_ref()
                .and_then(|data| data.projected(cell, i as usize, self.questions))
            {
                self.reads.insert(cell);
                return Ok(value);
            }
        }
        self.slot(derived.slot, pc)
    }
    fn resource(
        &mut self,
        i: u32,
        part: exact_core_eval::ResourcePart,
        pc: usize,
    ) -> Result<Value, Trap> {
        if !DATA {
            return Err(Trap::Malformed { pc });
        }
        let data = self.state.data.as_ref().ok_or(Trap::Malformed { pc })?;
        let i = i as usize;
        let cell = u32::try_from(data.cell(i, part)).map_err(|_| Trap::Malformed { pc })?;
        let value = self.slot(SlotsId(cell), pc)?;
        if matches!(part, exact_core_eval::ResourcePart::Value) {
            if let Some(items) = data.aggregate(i, self.questions.and_then(|q| q.get(&i))) {
                return Ok(items.clone());
            }
            if let Value::Unit = value {
                if let Some(baked) = self.state.baked.get(&i) {
                    return Ok(baked.read(self.state, i, true).clone());
                }
            }
        }
        Ok(value)
    }
}

/// Evaluate through the product's linked evaluator, which boot required.
fn eval(
    run: Option<crate::RunLink>,
    steps: &[Step],
    plan: &Plan,
    scope: &mut dyn Scope,
) -> Result<Value, Trap> {
    run.ok_or(Trap::Malformed { pc: 0 })?(steps, plan, scope)
}

mod boot;
use boot::launchable;
#[cfg(not(exact_core_product))]
pub use boot::DevelopmentLaunch;
pub use boot::{boot_linked, boot_product, boot_selected, Admitted};

/// Each distinct refusal is journaled once per commit.
/// The field bodies a render evaluated, over every node it produced.
#[cfg(debug_assertions)]
fn rendered_fields(rows: &[exact_core::keyed::tree::Node<Value>]) -> u64 {
    rows.iter()
        .map(|n| n.fields.len() as u64 + 2 + rendered_fields(&n.children))
        .sum()
}
#[cfg(not(debug_assertions))]
fn rendered_fields(_: &[exact_core::keyed::tree::Node<Value>]) -> u64 {
    0
}
fn once(mut lines: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    lines.retain(|line| seen.insert(line.clone()));
    lines
}

#[cfg(test)]
#[path = "state_work_tests.rs"]
pub(crate) mod work_tests;

#[cfg(all(test, debug_assertions))]
#[path = "state/data_work_tests.rs"]
mod data_work_tests;

#[cfg(test)]
#[path = "state/door_tests.rs"]
mod door_tests;

pub(crate) mod delivered;
pub use delivered::{
    delivered_interval, delivered_regions, delivered_rows, delivered_tabs, delivering, delivers,
    DeliveredRegion, DELIVERED,
};
#[cfg(test)]
mod budget_tests;
#[cfg(test)]
mod component_work_tests;
#[cfg(test)]
mod landed_tests;
#[cfg(test)]
mod local_write_tests;
#[cfg(test)]
mod remount_tests;
#[cfg(test)]
mod sibling_tests;

#[cfg(all(test, not(exact_core_no_std)))]
mod settings_tests;
#[cfg(test)]
mod update_wait_tests;

/// Contract MouseEvent fields in declaration order. A non-pointer press uses zeroes.
pub fn mouse_record(flags: u8, x: f64, y: f64, detail: f64) -> Value {
    Value::record(vec![
        Value::Bool(flags & 1 != 0),
        Value::Bool(flags & 2 != 0),
        Value::Bool(flags & 4 != 0),
        Value::Bool(flags & 8 != 0),
        Value::Number(x),
        Value::Number(y),
        Value::Number(detail),
    ])
}
