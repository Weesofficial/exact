//! A plan with the facts projection reads from all of it. Each expression
//! lowered reads them, so each is computed once per plan, not once per read.

use exact_core_engine::{
    style_snapshot::project_document, DevStyleSnapshot, IndexTables, PlanIndex,
};
use exact_core_route::{RouteTables, Routes};
use exact_kernel_style::{PropId, StyleId};
use exact_location::url::web_path_key;
use exact_plan::{
    bytecode::Instruction, ActionsId, ArmsId, BindingKind, BindingsRow, Code, ComponentDefsId,
    ComponentUsesId, HandlersId, HandlersRow, NodesId, NodesRow, Opcode, Plan as RawPlan,
    RegionKind, RegionsId, StrId, TimersRow, TypeKind, TypesId, Value,
};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Deref,
    rc::Rc,
    sync::{Arc, OnceLock},
};

/// Hash a declared type independently of its plan table indices.
pub(crate) fn type_key<T: serde::Serialize>(
    plan: &RawPlan,
    id: TypesId,
    depth: usize,
    seen: &mut BTreeMap<u32, [u8; 32]>,
    kind: fn(TypeKind) -> T,
) -> Result<[u8; 32], String> {
    if let Some(key) = seen.get(&id.0) {
        return Ok(*key);
    }
    if depth > 64 {
        return Err("Type exceeds 64 levels. Simplify the nested type.".into());
    }
    let ty = plan.type_(id);
    let element = ty
        .elem
        .map(|id| type_key(plan, id, depth + 1, seen, kind))
        .transpose()?;
    let fields = ty
        .fields
        .iter()
        .map(|id| {
            let field = plan.field(id);
            Ok((
                plan.str(field.name),
                type_key(plan, field.ty, depth + 1, seen, kind)?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let key = Sha256::digest(
        serde_json::json!([
            kind(ty.kind),
            plan.str(ty.name),
            plan.list_maximum(id),
            element,
            fields
        ])
        .to_string(),
    )
    .into();
    seen.insert(id.0, key);
    Ok(key)
}

pub(crate) fn descendants(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<exact_plan::ArmsId>,
    depth: u32,
    has_fact: &impl Fn(&NodesRow, u32) -> bool,
) -> bool {
    plan.nodes_at(parent, arm).any(|(id, node)| {
        has_fact(&node, depth) || descendants(plan, Some(NodesId(id as u32)), arm, depth, has_fact)
    }) || plan.regions_at(parent, arm).any(|(_, region)| {
        region
            .arms
            .iter()
            .any(|arm| descendants(plan, None, Some(arm), depth + 1, has_fact))
    })
}

pub(crate) fn first_prop(plan: &RawPlan, node: &NodesRow, id: PropId) -> Option<BindingsRow> {
    bindings(plan, node).find(|b| b.kind == BindingKind::Prop && b.id == id as u16)
}

pub(crate) fn first_style(plan: &RawPlan, node: &NodesRow, id: StyleId) -> Option<BindingsRow> {
    bindings(plan, node).find(|b| b.kind == BindingKind::Style && b.id == id as u16)
}

pub(crate) fn has_prop(mut rows: impl Iterator<Item = BindingsRow>, id: PropId) -> bool {
    rows.any(|b| b.kind == BindingKind::Prop && b.id == id as u16)
}

pub(crate) fn bindings<'a>(
    plan: &'a RawPlan,
    node: &NodesRow,
) -> impl Iterator<Item = BindingsRow> + 'a {
    node.bindings.iter().map(move |id| plan.binding(id))
}

pub(crate) fn decode(
    plan: &RawPlan,
    code: Code,
) -> Result<Vec<Instruction>, exact_plan::bytecode::DecodeError> {
    exact_plan::bytecode::instructions(plan.code(code)).collect()
}

pub(crate) fn guard_ops(plan: &Plan, code: Code) -> Option<Vec<(Opcode, u64)>> {
    exact_plan::bytecode::instructions(plan.code(code))
        .map(|op| op.map(|op| (op.op, op.args[0])))
        .collect::<Result<_, _>>()
        .ok()
}

/// Depth, string index and equality sense of a comparison with an item's name.
/// The caller checks that the item belongs to the intended visit.
pub(crate) fn visit_comparison(plan: &Plan, code: Code) -> Option<(u64, u64, bool)> {
    use Opcode::{Eq, Field, LoadItem, Ne, Return, Str};
    match guard_ops(plan, code)?.as_slice() {
        [(LoadItem, depth), (Field, 1), (Str, name), (op @ (Eq | Ne), _), (Return, _)]
        | [(Str, name), (LoadItem, depth), (Field, 1), (op @ (Eq | Ne), _), (Return, _)] => {
            Some((*depth, *name, *op == Eq))
        }
        _ => None,
    }
}

/// Only a single instruction followed by Return is a direct expression.
pub(crate) fn direct(plan: &RawPlan, code: Code) -> Option<Instruction> {
    let mut ops = exact_plan::bytecode::instructions(plan.code(code));
    let op = ops.next()?.ok()?;
    (ops.next()?.ok()?.op == Opcode::Return && ops.next().is_none()).then_some(op)
}

/// Follow direct aliases until the first expression that does work.
pub(crate) fn direct_source(
    plan: &RawPlan,
    mut code: Code,
    mut scope: Option<ArmsId>,
) -> Option<Instruction> {
    for _ in 0..=plan.derives.len() {
        let op = direct(plan, code)?;
        if op.op != Opcode::LoadDerive {
            return Some(op);
        }
        let derive = plan.derives.get(op.args[0] as usize)?;
        plan.frame_cut(scope, derive.owner)?;
        scope = derive.owner;
        code = derive.body;
    }
    None
}

/// Match two instructions followed by Return, with no trailing bytecode.
pub(crate) fn pair(plan: &RawPlan, code: Code) -> Option<[Instruction; 2]> {
    let mut ops = exact_plan::bytecode::instructions(plan.code(code));
    let pair = [ops.next()?.ok()?, ops.next()?.ok()?];
    (ops.next()?.ok()?.op == Opcode::Return && ops.next().is_none()).then_some(pair)
}

pub(crate) fn literal_string(plan: &RawPlan, code: Code) -> Option<&str> {
    let op = direct(plan, code)?;
    (op.op == Opcode::Str).then(|| plan.str(StrId(op.args[0] as u32)))
}

pub(crate) fn scalar_literal(plan: &RawPlan, code: Code) -> Option<Value> {
    let value = direct(plan, code)?;
    match value.op {
        Opcode::Number => Some(Value::Number(value.number)),
        Opcode::Bool => Some(Value::Bool(value.args[0] != 0)),
        Opcode::Str => Some(Value::str(plan.str(StrId(value.args[0] as u32)))),
        _ => None,
    }
}

pub(crate) fn style_literal(plan: &RawPlan, code: Code) -> Option<Value> {
    scalar_literal(plan, code).filter(|v| matches!(v, Value::Number(_)) || v.as_str().is_some())
}

pub(crate) struct Plan<'p> {
    plan: &'p exact_plan::Plan,
    pub(crate) idref_sources: Option<&'p contract::SourceMap>,
    pub(crate) event_fields: Option<&'p contract_lower::EventFields>,
    pub(crate) router_cache: Option<&'p RouterCache>,
    pub(crate) timers: Timers<'p>,
    pub(crate) locations: Option<&'p dyn crate::routes::LocationLookup>,
    pub(crate) facts: Facts,
}

#[derive(Clone, Copy)]
pub(crate) struct Timers<'p> {
    rows: &'p [TimersRow],
    selected: Option<&'p [usize]>,
}

impl<'p> Timers<'p> {
    fn original(&self, index: usize) -> usize {
        self.selected.map_or(index, |ids| ids[index])
    }

    pub(crate) fn indices(&self) -> std::ops::Range<usize> {
        0..self.selected.map_or(self.rows.len(), <[usize]>::len)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &'p TimersRow> + '_ {
        self.indices().map(|i| &self.rows[self.original(i)])
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.indices().is_empty()
    }
}

impl std::ops::Index<usize> for Timers<'_> {
    type Output = TimersRow;

    fn index(&self, index: usize) -> &TimersRow {
        &self.rows[self.original(index)]
    }
}

#[derive(Default)]
pub(crate) struct RouterCache {
    key: Option<[u8; 32]>,
    routes: OnceCell<Result<Option<Rc<Routes>>, String>>,
}

impl RouterCache {
    pub(crate) fn for_publication(&mut self, key: [u8; 32]) -> &Self {
        if self.key != Some(key) {
            self.key = Some(key);
            self.routes.take();
        }
        self
    }
}

/// Checked tables shared by all projection threads.
pub(crate) struct SharedRouting {
    pub(crate) routes: Result<Option<Arc<RouteTables>>, String>,
    pub(crate) index: Arc<IndexTables>,
}

impl SharedRouting {
    /// A router cache over the shared tables, with reading caches of its own.
    pub(crate) fn router_cache(&self) -> RouterCache {
        let routes = self
            .routes
            .clone()
            .map(|tables| tables.map(|tables| Rc::new(Routes::sharing(tables))));
        RouterCache {
            key: None,
            routes: routes.into(),
        }
    }

    /// A plan index over the shared tables, with evaluation caches of its own.
    pub(crate) fn index(&self) -> OnceCell<Rc<PlanIndex>> {
        Rc::new(PlanIndex::sharing(self.index.clone())).into()
    }
}

type Children = (Vec<usize>, Vec<usize>, Vec<usize>, Vec<usize>);
type ChildrenIndex = BTreeMap<(Option<exact_plan::NodesId>, Option<ArmsId>), Children>;

#[derive(Default)]
pub(crate) struct ViewIndex {
    pub(crate) url_prelude: [OnceLock<String>; 2],
    pub(crate) has_navigate_handler: OnceLock<bool>,
    pub(crate) has_href: OnceLock<bool>,
    pub(crate) split_ranges_only: OnceLock<bool>,
    pub(crate) opens_unmatched: OnceLock<bool>,
    pub(crate) route_hash: OnceLock<String>,
    pub(crate) unowned_scope: OnceLock<String>,
    pub(crate) native_route: OnceLock<crate::native_route::Invariants>,
    route_table: OnceLock<exact_route::Table>,
    route_index: OnceLock<exact_route::PatternIndex>,
    children: OnceLock<ChildrenIndex>,
    slot_callers: OnceLock<HashMap<ArmsId, ComponentUsesId>>,
    keyed_fills: OnceLock<BTreeSet<ComponentDefsId>>,
    pub(crate) constant_guards: OnceLock<Vec<(u32, usize)>>,
    pub(crate) every_page_lists: OnceLock<bool>,
    pub(crate) dialog_rows: OnceLock<crate::commands::DialogRows>,
    baked_arms: OnceLock<BTreeMap<exact_plan::RegionsId, usize>>,
    pub(crate) row_labels:
        OnceLock<BTreeMap<exact_plan::NodesId, crate::resource::range_rows::ButtonLabel>>,
}

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) replies: crate::live_replies::Replies,
    pub(crate) early_input: OnceCell<std::rc::Rc<crate::control::admission::Admission>>,
    pub(crate) drawings: crate::drawing::Drawings,
    pub(crate) worlds: crate::world::Worlds,
    pub(crate) tooltips: contract::TooltipSettings,
    pub(crate) mounted_refs: bool,
    pub(crate) shortcuts: Option<crate::shortcuts::Policy>,
    pub(crate) modules: crate::modules::Modules,
    pub(crate) app_module: crate::app_data::esm::AppModule,
    pub(crate) motion: crate::motion::Motion,
    pub(crate) media: crate::media::Media,
    pub(crate) development: bool,
    pub(crate) test_hooks: bool,
    pub(crate) id_declarations: OnceCell<crate::projection::props::idref::Declarations>,
    pub(crate) grouped_parts: OnceCell<BTreeMap<usize, crate::grouped::Part>>,
    dialog_arguments: Cell<Option<Box<Facts>>>,
    pub(crate) dialog_copies: OnceCell<Arc<[crate::projection::props::idref::ComponentCopy]>>,
    pub(crate) part_rules: RefCell<BTreeSet<String>>,
    pub(crate) materials: RefCell<BTreeSet<String>>,
    pub(crate) dialog_row_ids: RefCell<BTreeMap<usize, String>>,
    pub(crate) dialog_row_handlers: RefCell<BTreeSet<u32>>,
    pub(crate) scoped_dialog: Cell<bool>,
    pub(crate) unscoped_dialog: Cell<bool>,
    pub(crate) authored_tab_keys: BTreeSet<u32>,
    pub(crate) action_clock: OnceCell<bool>,
    focus_paths: OnceCell<BTreeSet<HandlersId>>,
    pub(crate) wall_fields: OnceCell<BTreeSet<String>>,
    pub(crate) adoption: OnceCell<crate::viewport_list::Adoption>,
    pub(crate) viewport_bake: BTreeMap<u32, (exact_plan::Value, bool)>,
    pub(crate) derive_cache: Cell<bool>,
    pub(crate) styles: Rc<crate::expr::StyleFacts>,
    pub(crate) snapshot_index: OnceCell<Rc<PlanIndex>>,
    #[cfg(test)]
    pub(crate) inline_finite_conditions_seed: Cell<bool>,
    pub(crate) shapes: OnceCell<crate::shapes::Shapes>,
    pub(crate) live_rows: RefCell<crate::projection::nodes::LiveRows>,
    pub(crate) expr_helpers: Cell<crate::expr::Helpers>,
    pub(crate) expr_finite: Cell<bool>,
    pub(crate) list_maximum: Cell<bool>,
    pub(crate) scalar_decoder: Cell<bool>,
    pub(crate) array_decoder: Cell<bool>,
    pub(crate) flat_view: Cell<bool>,
    pub(crate) outer_item_reads: RefCell<BTreeSet<(exact_plan::RegionsId, exact_plan::RegionsId)>>,
    pub(crate) route_inputs: BTreeSet<usize>,
    pub(crate) view_each: Cell<bool>,
    /// Whether `each` takes the start of the row key as its first argument, in every call of a view.
    pub(crate) each_prefix: Cell<bool>,
    pub(crate) compared_rows: RefCell<BTreeMap<usize, Vec<usize>>>,
    pub(crate) display_rows: RefCell<BTreeSet<usize>>,
    pub(crate) filtered_rows: Cell<bool>,
    pub(crate) range_selection: Cell<bool>,
    pub(crate) fixed_text_range: Cell<bool>,
    // Whether a fixed button range reads state, absent without such ranges.
    pub(crate) fixed_buttons: Cell<Option<bool>>,
    pub(crate) range_prior: Cell<bool>,
    pub(crate) filtered_text: Cell<bool>,
    pub(crate) covered_regions: Cell<bool>,
    /// A live route session owns the change or blur of a departing field.
    pub(crate) route_blur: Cell<bool>,
    /// View emission found cached rows or mounted scopes that need rollback.
    pub(crate) cache_journal: Cell<bool>,
    pub(crate) member_collection: Cell<bool>,
    pub(crate) member_version: Cell<bool>,
    pub(crate) visit_resource_inputs: Cell<bool>,
    pub(crate) binding_instances: OnceCell<bool>,
    /// Whether a view of a split keeps binding scopes of its own accord.
    pub(crate) own_instances: OnceCell<bool>,
    pub(crate) leaf_slots: OnceCell<BTreeSet<u32>>,
    /// The leaf slots that some page leaves out of its rows.
    pub(crate) leaf_row_slots: OnceCell<BTreeSet<u32>>,
    pub(crate) binding_graph: Cell<bool>,
    /// The page carries the function that keeps the records of an answer.
    pub(crate) keeps_records: Cell<bool>,
    pub(crate) passive_lists: OnceCell<bool>,
    pub(crate) hatch_bindings: OnceCell<Vec<usize>>,
    pub(crate) derive_functions: RefCell<BTreeMap<u32, String>>,
    pub(crate) view: Arc<ViewIndex>,
    #[cfg(test)]
    pub(crate) route_index_work: Cell<u64>,
    #[cfg(test)]
    pub(crate) scan_route_patterns: bool,
    #[cfg(test)]
    pub(crate) publication_work: std::rc::Rc<crate::census::PublicationWork>,
    /// Guard membership is invariant across route documents.
    pub(crate) name_guards: std::rc::Rc<OnceCell<crate::regions::NameGuards>>,
    pub(crate) route_handlers: OnceCell<usize>,
    pub(crate) excluded_def_arms: OnceCell<BTreeSet<ArmsId>>,
    /// A route-name-only guard's selected arm; URL parameters stay live.
    pub(crate) route_arms: Option<std::collections::BTreeMap<u32, usize>>,
    /// A cold document needs URL reads, but has not activated the navigation session.
    pub(crate) cold_region: Option<ColdRegion>,
    pub(crate) route_href: Cell<bool>,
    pub(crate) fragment_href: Cell<bool>,
    pub(crate) route_encode: Cell<bool>,
    pub(crate) embed_non_doc: Cell<bool>,
    pub(crate) href_writes: OnceCell<BTreeMap<u32, Vec<exact_plan::Code>>>,
    pub(crate) reached: OnceCell<crate::active::Reached>,
    local_slots: OnceCell<HashMap<exact_plan::ArmsId, Vec<(usize, u32)>>>,
    /// Slots a handler's action writes (`active::writable`).
    pub(crate) writable: OnceCell<BTreeSet<u32>>,
    pub(crate) changing_slots: OnceCell<BTreeSet<u32>>,
    pub(crate) length_stops: OnceCell<crate::bindings::stops::Stops>,
    pub(crate) color_literals: RefCell<BTreeMap<u32, crate::option_color::Literals>>,
    pub(crate) fixed_values: RefCell<BTreeMap<(u32, u32), Option<exact_plan::Value>>>,
    pub(crate) bodies: Cell<crate::active::Bodies>,
    pub(crate) slot_reads: RefCell<BTreeMap<(u32, u32), BTreeSet<u32>>>,
    pub(crate) derive_checks: OnceCell<Vec<crate::derive::BodyChecks>>,
    pub(crate) validation_writes: OnceCell<BTreeSet<u32>>,
    pub(crate) failures: OnceCell<crate::resource::sources::Failures>,
    /// Whether any reachable code does arithmetic (`resource::guarded`).
    pub(crate) guarded: OnceCell<bool>,
    pub(crate) finite_writes: OnceCell<Option<HashSet<crate::visit_writes::finite_writes::Site>>>,
    pub(crate) effects: Rc<RefCell<HashMap<exact_plan::Code, crate::derive::Effects>>>,
    pub(crate) app_id: Option<String>,
    pub(crate) commands: OnceCell<crate::commands::Selection>,
    pub(crate) controlled: OnceCell<bool>,
    pub(crate) direct_form: OnceCell<bool>,
    pub(crate) login_forms: OnceCell<BTreeMap<usize, usize>>,
    pub(crate) scalar_fallback: OnceCell<bool>,
    mouse_record: OnceCell<bool>,
    pub(crate) derive_transaction: OnceCell<bool>,
    pub(crate) dynamic_setter: Cell<bool>,
    pub(crate) changing_mode: OnceCell<bool>,
    pub(crate) mode_literals: RefCell<BTreeMap<(u32, u32), Option<String>>>,
    pub(crate) mode_tuples: RefCell<BTreeMap<u32, crate::mode::Tuples>>,
    pub(crate) window_pins: OnceCell<bool>,
    pub(crate) list_windows: OnceCell<BTreeMap<usize, crate::list_window::Window>>,
    pub(crate) window_regions: OnceCell<BTreeSet<usize>>,
    pub(crate) outlet_key: OnceCell<Option<exact_plan::Code>>,
    pub(crate) ink_boundaries: OnceCell<Result<Vec<crate::mode::Ink>, String>>,
    pub(crate) local_actions: bool,
    pub(crate) mounted_turn: bool,
    pub(crate) live_length: bool,
    pub(crate) dead_length_arms: Rc<OnceCell<BTreeSet<exact_plan::ArmsId>>>,
    pub(crate) height_drag: OnceCell<crate::height_drag::Checked>,
    pub(crate) has_press_haptic: OnceCell<bool>,
    pub(crate) emitted_press_haptic: Cell<bool>,
    pub(crate) transition_css: Cell<bool>,
    pub(crate) local_insets: Cell<u32>,
    pub(crate) container_units: Cell<bool>,
    action_bodies: OnceCell<HashSet<exact_plan::Code>>,
    multiple_handlers: OnceCell<bool>,
    pub(crate) transactional: OnceCell<bool>,
    pub(crate) keyed_resources: OnceCell<bool>,
    pub(crate) bound_split: OnceCell<bool>,
    pub(crate) joined: OnceCell<bool>,
    pub(crate) keyed_stack: OnceCell<bool>,
    pub(crate) has_tabpanel: OnceCell<bool>,
    pub(crate) covering_css: OnceCell<String>,
    pub(crate) route_ops: OnceCell<crate::routes::Operations>,
    pub(crate) scroll_retention: OnceCell<bool>,
    pub(crate) indexed: Rc<OnceCell<bool>>,
    pub(crate) url_input: Rc<[OnceCell<Option<crate::url_inputs::Input>>; 2]>,
    viewport_reads: Rc<OnceCell<exact_plan_analysis::viewport_reads::Reads>>,
    pub(crate) route_options: crate::routes::codec::Options,
    pub(crate) wake_door: OnceCell<String>,
    /// Single-session transactional route-template splitting.
    pub(crate) tx_split: bool,
    /// The opening address can select a different view from the published one.
    pub(crate) variable_address: bool,
    /// Whether the document's patch can read a row that only says "leave this subtree alone".
    pub(crate) keeps_static: Cell<bool>,
    /// Unified release single-session optimization predicate.
    pub(crate) release_single_session: bool,
    /// Build-time folded pure computed root derives.
    pub(crate) tx_constant_derives: ConstantDerives,
    /// Build-time decoded local `assets/*` image pixel dimensions.
    pub(crate) asset_dims: Arc<BTreeMap<String, (u32, u32)>>,
    /// Build-time content-hashed URLs for collected local `assets/*` files (`LLP 1240.006` D1).
    pub(crate) asset_urls: Arc<BTreeMap<String, String>>,
}

/// Content-hashed, reference-counted map of folded constant root derives (`O(1)` clone and key).
#[derive(Clone, Default)]
pub(crate) struct ConstantDerives {
    map: Rc<BTreeMap<u32, String>>,
    hash: [u8; 32],
}

impl ConstantDerives {
    pub(crate) fn new(map: BTreeMap<u32, String>) -> Self {
        use sha2::{Digest, Sha256};
        if map.is_empty() {
            return Self::default();
        }
        let mut h = Sha256::new();
        for (&id, lit) in &map {
            h.update(id.to_le_bytes());
            h.update((lit.len() as u64).to_le_bytes());
            h.update(lit.as_bytes());
        }
        Self {
            map: Rc::new(map),
            hash: h.finalize().into(),
        }
    }

    pub(crate) fn hash(&self) -> [u8; 32] {
        self.hash
    }
}

impl Deref for ConstantDerives {
    type Target = BTreeMap<u32, String>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl Facts {
    pub(crate) fn worker(&self) -> impl Fn() -> Self + Copy + Send + '_ {
        crate::route_documents::worker_inputs!(
            self,
            replies,
            drawings,
            worlds,
            tooltips,
            mounted_refs,
            shortcuts,
            modules,
            app_module,
            motion,
            media,
            development,
            test_hooks,
            authored_tab_keys,
            route_options,
            app_id,
            tx_split,
            release_single_session,
            asset_dims,
            asset_urls,
            view,
        )
    }

    fn share_view_with(&self, target: &mut Self) {
        target.replies.clone_from(&self.replies);
        target.asset_dims.clone_from(&self.asset_dims);
        target.asset_urls.clone_from(&self.asset_urls);
        target.app_module.clone_from(&self.app_module);
        target.test_hooks = self.test_hooks;
        target.route_options.clone_from(&self.route_options);
        target.dead_length_arms.clone_from(&self.dead_length_arms);
        #[cfg(test)]
        if self.publication_work.rebuild_view_index {
            return;
        }
        target.view.clone_from(&self.view);
    }

    fn copy_to_selection(&self, target: &mut Self, development: bool) {
        target.development = development;
        target.mounted_refs = self.mounted_refs;
        target.embed_non_doc.set(self.embed_non_doc.get());
        target.drawings = self.drawings.clone();
        target.worlds = self.worlds.clone();
        target.modules = self.modules.clone();
        target.motion = self.motion.clone();
        target.media = self.media.clone();
        target.mounted_turn = self.mounted_turn;
        target.viewport_bake = self.viewport_bake.clone();
        target.route_arms = self.route_arms.clone();
        target.authored_tab_keys = self.authored_tab_keys.clone();
        target.cold_region = self.cold_region.clone();
        target.tx_split = self.tx_split;
        target.variable_address = self.variable_address;
        target.release_single_session = self.release_single_session;
        target.tx_constant_derives = self.tx_constant_derives.clone();
    }

    pub(crate) fn local_turn(&self) -> bool {
        self.mounted_turn || self.live_length
    }

    /// A field can change the destination only in a turn that owns the router.
    /// The publisher excludes such writes from split transactions.
    pub(crate) fn blur_redirects(&self) -> bool {
        self.route_blur.get() && !self.tx_split
    }
}

#[derive(Clone)]
pub(crate) struct ColdRegion {
    pub(crate) prelude: String,
    pub(crate) has_url: bool,
    pub(crate) module_url: bool,
    pub(crate) slots: Vec<u32>,
}

impl<'p> Plan<'p> {
    pub(crate) fn route_entry_type(&self) -> Option<TypesId> {
        self.types
            .iter()
            .position(|ty| self.str(ty.name) == "Entry")
            .map(|id| TypesId(id as u32))
    }

    /// A Field operand is a position within the record's own field range.
    pub(crate) fn field_type(&self, ty: TypesId, position: usize) -> Option<TypesId> {
        let row = self.types.get(ty.0 as usize)?;
        row.fields.iter().nth(position).map(|id| self.field(id).ty)
    }

    /// Operands consumed and whether a value replaces them on the fallthrough path.
    /// Map and filter account for their callback as one operation. A return ends
    /// the path, leaving the result for the analysis to inspect.
    pub(crate) fn stack_effect(
        &self,
        ins: &exact_plan::bytecode::Instruction,
    ) -> Option<(usize, bool)> {
        use exact_plan::Opcode as O;
        let id = ins.args[0] as usize;
        Some(match ins.op {
            O::Jump
            | O::JumpIfNone
            | O::DropLocal
            | O::Refresh
            | O::MoreResource
            | O::RetryResource
            | O::Return => (0, false),
            O::JumpIfFalse | O::Pop | O::BindLocal | O::StoreSlot => (1, false),
            O::Command | O::CallActionProp => (ins.args[1] as usize, false),
            O::Send => (ins.args[2] as usize, false),
            O::Call => (exact_plan::Stdlib::from_wire(id as u8)?.arity(), true),
            O::Number
            | O::Bool
            | O::Str
            | O::None
            | O::Unit
            | O::LoadSlot
            | O::LoadDerive
            | O::LoadParam
            | O::LoadItem
            | O::LoadIndex
            | O::LoadBound
            | O::LoadLocal => (0, true),
            op if crate::active::reads_request_state(op) => (0, true),
            O::Field | O::Some | O::Unwrap | O::Map | O::Filter => (1, true),
            O::List => (id, true),
            O::CallFn => (usize::from(self.functions.get(id)?.arity), true),
            O::NativeProps => (id * 2, true),
            O::Record => (self.types[id].fields.len as usize, true),
            op => (crate::expr::primitive_arity(op)?, true),
        })
    }

    pub(crate) fn new(plan: &'p exact_plan::Plan) -> Self {
        Self::with_facts(plan, Facts::default())
    }

    pub(crate) fn with_facts(plan: &'p exact_plan::Plan, facts: Facts) -> Self {
        Plan {
            plan,
            idref_sources: None,
            event_fields: None,
            router_cache: None,
            timers: Timers {
                rows: &plan.timers,
                selected: None,
            },
            locations: None,
            facts,
        }
    }

    /// Argument proofs share slot and arithmetic scans. Their helper selections
    /// must stay out of the script, and each argument keeps its caller's scope.
    pub(crate) fn with_dialog_arguments<T>(&self, check: impl FnOnce(&Plan) -> T) -> T {
        let cache = &self.facts.dialog_arguments;
        let mut facts = cache.take().unwrap_or_else(|| {
            #[cfg(test)]
            crate::census::record_visit(&self.facts.publication_work.dialog_argument_plans);
            Box::default()
        });
        let proof = Plan::with_facts(self.plan, *facts);
        let result = check(&proof);
        *facts = proof.facts;
        cache.set(Some(facts));
        result
    }

    /// Index reads depend on the underlying bytecode, even in an isolated ID proof.
    pub(crate) fn unselected(&self) -> Plan<'p> {
        let mut plan = Plan::new(self.plan);
        plan.facts.effects.clone_from(&self.facts.effects);
        plan.facts.indexed.clone_from(&self.facts.indexed);
        plan.facts.url_input.clone_from(&self.facts.url_input);
        plan.facts
            .viewport_reads
            .clone_from(&self.facts.viewport_reads);
        plan
    }

    pub(crate) fn selection(&self) -> Plan<'p> {
        let mut plan = self.unselected();
        self.facts.share_view_with(&mut plan.facts);
        plan.router_cache = self.router_cache;
        plan.event_fields = self.event_fields;
        plan.timers = self.timers;
        plan.locations = self.locations;
        plan.facts.name_guards.clone_from(&self.facts.name_guards);
        plan.facts.route_inputs.clone_from(&self.facts.route_inputs);
        #[cfg(test)]
        plan.facts
            .publication_work
            .clone_from(&self.facts.publication_work);
        plan
    }

    /// A route writer needs the app's capabilities as well as the selected view.
    pub(crate) fn route_selection(&self, development: bool) -> Plan<'p> {
        let mut plan = self.selection();
        self.facts.copy_to_selection(&mut plan.facts, development);
        plan
    }

    pub(crate) fn for_projection<'a>(source: &Plan<'a>, booted: &'a exact_plan::Plan) -> Plan<'a> {
        let mut out = Plan::new(booted);
        source.facts.share_view_with(&mut out.facts);
        out.facts.tx_split = source.facts.tx_split;
        out.facts.release_single_session = source.facts.release_single_session;
        out.facts
            .tx_constant_derives
            .clone_from(&source.facts.tx_constant_derives);
        out.locations = source.locations;
        out
    }

    pub(crate) fn delay_code(&self, index: usize) -> Option<exact_plan::Code> {
        self.plan
            .delay_for_timer(exact_plan::TimersId(self.timers.original(index) as u32))
    }

    pub(crate) fn external_actions(&self) -> impl Iterator<Item = ActionsId> + '_ {
        self.module_events
            .iter()
            .map(|e| e.action)
            .chain(self.tools.iter().map(|t| t.action))
            .chain(self.sequences.iter().filter_map(|s| s.ended))
    }

    pub(crate) fn mutation_actions(&self) -> impl Iterator<Item = ActionsId> + '_ {
        self.mutations
            .iter()
            .filter_map(|m| m.then)
            .chain(self.mutation_failures.iter().map(|row| row.action))
    }

    pub(crate) fn mutation_arms(&self, index: usize) -> impl Iterator<Item = ActionsId> {
        self.mutations[index]
            .then
            .into_iter()
            .chain(self.failure_action(index))
    }

    pub(crate) fn timer_inputs(&self, index: usize) -> impl Iterator<Item = exact_plan::Code> {
        let t = &self.timers[index];
        [t.gate, t.key].into_iter().chain(self.delay_code(index))
    }

    pub(crate) fn timer_codes(&self, index: usize) -> impl Iterator<Item = exact_plan::Code> {
        self.timer_inputs(index)
            .chain([self.action(self.timers[index].action).body])
    }

    /// Stop at the first matching instruction, including those in derives and source inputs.
    pub(crate) fn any_instruction(
        &self,
        roots: Vec<Code>,
        mut test: impl FnMut(&Instruction) -> bool,
    ) -> bool {
        let mut found = false;
        crate::active::visit(self, roots, |ops, pending| {
            if ops.iter().any(&mut test) {
                found = true;
                pending.clear();
            }
        });
        found
    }

    pub(crate) fn all_resource_inputs(&self) -> impl Iterator<Item = Code> + '_ {
        self.resources
            .iter()
            .flat_map(|r| crate::active::resource_inputs(self, r))
    }

    pub(crate) fn all_timer_codes(&self) -> impl Iterator<Item = exact_plan::Code> + '_ {
        self.timers.indices().flat_map(|i| self.timer_codes(i))
    }

    pub(crate) fn select_timers<'a>(&'a self, ids: &'a [usize]) -> Plan<'a> {
        let mut plan = self.route_selection(false);
        plan.timers.selected = Some(ids);
        plan
    }

    pub(crate) fn takes_mouse_record(&self) -> bool {
        *self
            .facts
            .mouse_record
            .get_or_init(|| self.plan.takes_mouse_record())
    }

    pub(crate) fn handler(&self, id: HandlersId) -> std::borrow::Cow<'_, HandlersRow> {
        let index = id.0 as usize;
        let row = &self.handlers[index];
        if self.facts.route_inputs.contains(&index) {
            std::borrow::Cow::Owned(HandlersRow {
                event: exact_plan::EventKind::Press,
                ..row.clone()
            })
        } else {
            std::borrow::Cow::Borrowed(row)
        }
    }

    pub(crate) fn events(
        &self,
        node: &NodesRow,
    ) -> impl Iterator<Item = exact_plan::EventKind> + '_ {
        node.handlers.iter().map(move |id| self.handler(id).event)
    }

    fn cached_routes(&self, cache: &RouterCache) -> Result<Option<Rc<Routes>>, String> {
        cache
            .routes
            .get_or_init(|| {
                if self.router.is_none() {
                    return Ok(None);
                }
                #[cfg(all(test, debug_assertions))]
                if let Some(work) = &self.facts.publication_work.routing {
                    use std::sync::atomic::Ordering::Relaxed;
                    work.metadata.fetch_add(1, Relaxed);
                    work.table_checks.fetch_add(1, Relaxed);
                }
                Routes::with_index(self.plan, true).map(|r| Some(Rc::new(r)))
            })
            .clone()
    }

    pub(crate) fn multiple_handlers(&self) -> bool {
        *self.facts.multiple_handlers.get_or_init(|| {
            self.nodes.iter().any(|n| {
                #[cfg(test)]
                crate::census::record_visit(&self.facts.publication_work.handler_node_visits);
                n.handlers.len > 1
            })
        })
    }

    pub(crate) fn is_action_body(&self, code: exact_plan::Code) -> bool {
        self.facts
            .action_bodies
            .get_or_init(|| {
                self.actions
                    .iter()
                    .map(|action| {
                        #[cfg(test)]
                        crate::census::record_visit(
                            &self.facts.publication_work.action_body_visits,
                        );
                        action.body
                    })
                    .collect()
            })
            .contains(&code)
    }

    pub(crate) fn viewport_reads(&self) -> &exact_plan_analysis::viewport_reads::Reads {
        self.facts
            .viewport_reads
            .get_or_init(|| exact_plan_analysis::viewport_reads::Reads::of(self))
    }

    pub(crate) fn evaluation_router(&self) -> Result<Option<Rc<Routes>>, String> {
        #[cfg(test)]
        if self.facts.publication_work.rebuild_evaluation_router {
            return self.cached_routes(&RouterCache::default());
        }
        match self.router_cache {
            Some(cache) => self.cached_routes(cache),
            None => self
                .router
                .is_some()
                .then(|| Routes::new(self.plan).map(Rc::new))
                .transpose(),
        }
    }

    pub(crate) fn boot(&self, url: &str) -> Result<DevStyleSnapshot, Box<exact_diag::Diagnostic>> {
        self.boot_document(url, false)
    }

    pub(crate) fn boot_document(
        &self,
        url: &str,
        ordinals: bool,
    ) -> Result<DevStyleSnapshot, Box<exact_diag::Diagnostic>> {
        let fresh = RouterCache::default();
        let cache = self.router_cache.unwrap_or(&fresh);
        let index = &self.facts.snapshot_index;
        #[cfg(test)]
        let fresh_index = OnceCell::new();
        #[cfg(test)]
        let (cache, index) = if self.facts.publication_work.rebuild_router {
            (&fresh, &fresh_index)
        } else {
            (cache, index)
        };
        let unsupported = |error| {
            Box::new(crate::projection::unsupported(format!(
                "Static settlement failed: {error}"
            )))
        };
        let routes = self.cached_routes(cache).map_err(unsupported)?;
        #[cfg(all(test, debug_assertions))]
        if let Some(work) = &self.facts.publication_work.routing {
            work.launch_visits
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let index = index.get_or_init(|| self.new_index());
        project_document(index, url, routes, &[], ordinals).map_err(unsupported)
    }

    fn new_index(&self) -> Rc<PlanIndex> {
        #[cfg(test)]
        {
            let rows = &self.facts.publication_work.copied_route_rows;
            rows.set(rows.get() + self.routes.len());
        }
        #[cfg(all(test, debug_assertions))]
        if let Some(work) = &self.facts.publication_work.routing {
            work.indexes
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Rc::new(PlanIndex::new(Arc::new(self.plan.clone())))
    }

    /// Builds this publication's routing tables and plan index, or reads the ones built.
    pub(crate) fn shared_routing(&self) -> SharedRouting {
        let cache = self
            .router_cache
            .expect("a publication plan caches its router");
        let routes = self.cached_routes(cache);
        SharedRouting {
            routes: routes.map(|routes| routes.map(|routes| routes.tables().clone())),
            index: self
                .facts
                .snapshot_index
                .get_or_init(|| self.new_index())
                .tables()
                .clone(),
        }
    }

    pub(crate) fn route_table(&self) -> &exact_route::Table {
        self.facts
            .view
            .route_table
            .get_or_init(|| exact_core_route::route_table(self.plan))
    }

    fn count_route_node(&self) {
        #[cfg(test)]
        self.facts
            .route_index_work
            .set(self.facts.route_index_work.get() + 1);
    }

    pub(crate) fn route_index(&self) -> &exact_route::PatternIndex {
        self.facts.view.route_index.get_or_init(|| {
            let mut table = std::borrow::Cow::Borrowed(self.route_table());
            for (i, row) in self.route_table().routes.iter().enumerate() {
                if row.notfound {
                    continue;
                }
                let key = web_path_key(&row.pattern, true).expect("checked web pattern");
                if key != row.pattern {
                    table.to_mut().routes[i].pattern = key.into_owned();
                }
            }
            table.pattern_index(|| self.count_route_node())
        })
    }

    pub(crate) fn route_pattern(&self, url: &str) -> Option<usize> {
        let path = web_path_key(url.split(['?', '#']).next()?, false)?;
        #[cfg(test)]
        if self.facts.scan_route_patterns {
            return self.scan_route_patterns(&path);
        }
        self.route_index().lookup(&path, || self.count_route_node())
    }

    #[cfg(test)]
    fn scan_route_patterns(&self, path: &str) -> Option<usize> {
        let segments = |path: &str| {
            if path == "/" {
                0
            } else {
                path[1..].split('/').count()
            }
        };
        self.routes.iter().position(|row| {
            self.count_route_node();
            if row.notfound {
                return false;
            }
            let pattern = web_path_key(self.str(row.pattern), true).unwrap();
            segments(&pattern) == segments(path)
                && pattern[1..]
                    .split('/')
                    .zip(path[1..].split('/'))
                    .all(|(part, input)| {
                        if part.starts_with(':') {
                            !input.is_empty()
                        } else {
                            part == input
                        }
                    })
        })
    }

    pub(crate) fn baked_arms(&self) -> &BTreeMap<exact_plan::RegionsId, usize> {
        self.facts.view.baked_arms.get_or_init(|| {
            self.regions
                .iter()
                .enumerate()
                .filter(|(_, region)| region.kind == exact_plan::RegionKind::When)
                .filter_map(|(id, region)| {
                    crate::baked_arms::browser_branch(self, region.subject)
                        .map(|branch| (exact_plan::RegionsId(id as u32), branch))
                })
                .collect()
        })
    }

    /// The arm a settled route selection takes in a region: its recorded arm, or the false
    /// arm of an indexed route-name guard that a sparse selection leaves out. Baked app-data
    /// arms stay separate, so a selection never changes which sites the plan reaches.
    pub(crate) fn route_arm(&self, region: u32) -> Option<usize> {
        let arms = self.facts.route_arms.as_ref()?;
        arms.get(&region)
            .copied()
            .or_else(|| crate::regions::unmatched_name_guard(self, region).then_some(1))
    }

    pub(crate) fn baked_arm(&self, arm: exact_plan::ArmsId) -> bool {
        let region = self.arm(arm).region;
        self.baked_arms()
            .get(&region)
            .is_none_or(|&index| self.region(region).arms.iter().nth(index) == Some(arm))
    }

    pub(crate) fn caller_arm(&self, site: &exact_plan::ComponentUsesRow) -> Option<ArmsId> {
        site.arm
            .or_else(|| site.parent.and_then(|id| self.node(id).arm))
    }

    // Plan validation requires a node or region to share its parent's arm.
    // Follow only region edges to visit each enclosing arm once, innermost first.
    pub(crate) fn arm_path(
        &self,
        mut arm: Option<ArmsId>,
    ) -> impl Iterator<Item = (ArmsId, RegionsId)> + '_ {
        std::iter::from_fn(move || {
            let id = arm?;
            let region = self.arm(id).region;
            arm = self.region(region).arm;
            Some((id, region))
        })
    }

    /// A slot fill runs in its caller's scope. Replace its root carrier with
    /// the caller's path so row and match operands keep their original depths.
    pub(crate) fn lexical_arms(&self, arm: Option<ArmsId>) -> Vec<(ArmsId, RegionsId)> {
        let mut arms: Vec<_> = self.arm_path(arm).collect();
        if arms.is_empty() || self.component_use_frames.is_empty() {
            return arms;
        }
        while let Some(call) = arms.last().and_then(|(arm, _)| self.fill_call(*arm)) {
            arms.pop();
            arms.extend(self.arm_path(self.caller_arm(call)));
        }
        arms
    }

    /// The call whose children `arm` holds.
    pub(crate) fn fill_call(&self, arm: ArmsId) -> Option<&exact_plan::ComponentUsesRow> {
        let callers = self.facts.view.slot_callers.get_or_init(|| {
            self.component_use_frames
                .iter()
                .filter_map(|frame| Some((frame.slot_arm?, frame.use_id)))
                .collect()
        });
        callers.get(&arm).map(|id| self.component_use(*id))
    }

    /// Children need an occurrence key when a component shows them in a loop, at several
    /// outlets, or through another component that repeats them.
    pub(crate) fn keyed_fills(&self) -> &BTreeSet<ComponentDefsId> {
        self.facts.view.keyed_fills.get_or_init(|| {
            let mut seen = BTreeSet::new();
            let mut repeated = BTreeSet::new();
            let mut forwarded = HashMap::<_, Vec<_>>::new();
            for slot in &self.component_slots {
                if !seen.insert(slot.def) {
                    repeated.insert(slot.def);
                    continue;
                }
                let mut arm = slot.arm;
                while let Some(id) = arm {
                    let region = self.region(self.arm(id).region);
                    if region.kind == RegionKind::Each {
                        repeated.insert(slot.def);
                        break;
                    }
                    arm = if let Some(call) = self.fill_call(id) {
                        forwarded.entry(call.def).or_default().push(slot.def);
                        self.caller_arm(call)
                    } else {
                        region.arm
                    };
                }
            }
            let mut pending: Vec<_> = repeated.iter().copied().collect();
            while let Some(def) = pending.pop() {
                for caller in forwarded.remove(&def).unwrap_or_default() {
                    if repeated.insert(caller) {
                        pending.push(caller);
                    }
                }
            }
            repeated
        })
    }

    pub(crate) fn repeat_regions(
        &self,
        arm: Option<ArmsId>,
    ) -> impl Iterator<Item = RegionsId> + '_ {
        self.arm_path(arm)
            .filter_map(|(_, id)| (self.region(id).kind == RegionKind::Each).then_some(id))
    }

    // A loop may enclose ordinary nodes and conditional regions before the active site.
    pub(crate) fn repeated(&self, arm: Option<ArmsId>) -> bool {
        self.repeat_regions(arm).next().is_some()
    }

    /// Whether the view emits a list whose rows extend an outer key. It must count every such list
    /// that `view_arms::regions` emits, or that list's rows lose the outer key.
    fn has_nested_rows(&self) -> bool {
        self.regions.iter().enumerate().any(|(id, region)| {
            crate::viewport_list::nested_each(self, id)
                && crate::regions::included(self, region.parent, region.arm)
                && self
                    .arm_path(region.arm)
                    .all(|(arm, _)| !crate::bindings::dead_length_arms(self).contains(&arm))
        })
    }

    /// Rows inside rows need their parent's key in front, unless the whole key is written already.
    pub(crate) fn note_nested_rows(&self, qualified: bool) {
        let prefix = !self.facts.flat_view.get() && !qualified && self.has_nested_rows();
        self.facts.each_prefix.set(prefix);
    }

    pub(crate) fn baked_site(&self, node: &exact_plan::NodesRow) -> bool {
        self.baked_path(node.arm)
    }

    pub(crate) fn baked_path(&self, arm: Option<ArmsId>) -> bool {
        self.baked_arms().is_empty() || self.arm_path(arm).all(|(id, _)| self.baked_arm(id))
    }

    pub(crate) fn view_nodes(&self) -> impl Iterator<Item = (usize, exact_plan::NodesRow)> + '_ {
        self.nodes
            .iter()
            .enumerate()
            .filter(move |(_, node)| self.baked_site(node))
    }

    pub(crate) fn view_bindings(&self) -> impl Iterator<Item = exact_plan::BindingsRow> + '_ {
        self.view_nodes()
            .flat_map(move |(_, node)| bindings(self, &node))
    }

    /// A shared component reads the field only for callers that need it.
    pub(crate) fn event_field_read(&self, action: ActionsId, field: &str) -> Option<String> {
        let read = self.event_fields?.get(field)?;
        if let Some(slots) = read.forwarded.get(&action) {
            let (_, name) = field.split_once('.')?;
            return Some(
                slots
                    .iter()
                    .map(|slot| format!("$f[{slot}].{name}"))
                    .collect::<Vec<_>>()
                    .join("||"),
            );
        }
        read.actions.contains(&action).then(|| "true".into())
    }

    /// Listeners below a reader of the same event, including through slot fills.
    pub(crate) fn focus_paths(&self) -> &BTreeSet<HandlersId> {
        self.facts.focus_paths.get_or_init(|| {
            use exact_plan::EventKind::{Focusin, Focusout};
            let mut paths = BTreeSet::new();
            let Some(read) = self
                .event_fields
                .and_then(|fields| fields.get(crate::events::WITHIN))
            else {
                return paths;
            };
            for node in self.nodes.iter() {
                for id in node.handlers.iter() {
                    let event = self.handler(id).event;
                    if !matches!(event, Focusin | Focusout) {
                        continue;
                    }
                    let parents = exact_core_plan::ancestor_nodes(self, node.parent, node.arm);
                    if parents.into_iter().any(|p| {
                        self.node(p).handlers.iter().any(|ancestor| {
                            let h = self.handler(ancestor);
                            h.event == event && read.actions.contains(&h.action)
                        })
                    }) {
                        paths.insert(id);
                    }
                }
            }
            paths
        })
    }

    pub(crate) fn shared_focus_path(&self) -> bool {
        !self.component_uses.is_empty() && !self.focus_paths().is_empty()
    }

    // An action prop has an empty body. Its callers supply the actions that run,
    // possibly through another component's prop at the same use site.
    pub(crate) fn action_targets(&self, mut pending: Vec<ActionsId>) -> Vec<ActionsId> {
        let mut seen = BTreeSet::new();
        let mut targets = Vec::new();
        while let Some(action) = pending.pop() {
            if !seen.insert(action.0) {
                continue;
            }
            if let Some((def, slot)) = self.component_action_prop(action) {
                pending.extend(
                    self.component_use_frames
                        .iter()
                        .filter(|f| self.component_use(f.use_id).def == def)
                        .filter_map(|f| f.action_args.iter().nth(slot as usize))
                        .map(|id| self.component_use_action(id).target),
                );
            } else {
                targets.push(action);
            }
        }
        targets
    }

    pub(crate) fn view_handlers(
        &self,
    ) -> impl Iterator<Item = std::borrow::Cow<'_, HandlersRow>> + '_ {
        self.view_nodes()
            .flat_map(move |(_, node)| node.handlers.iter().map(move |id| self.handler(id)))
    }
    fn children_all(&self, parent: Option<exact_plan::NodesId>, arm: Option<ArmsId>) -> &Children {
        static EMPTY: Children = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        if arm.is_some_and(|id| !self.baked_arm(id)) {
            return &EMPTY;
        }
        let children = self.facts.view.children.get_or_init(|| {
            let mut index = ChildrenIndex::new();
            for (i, row) in self.nodes.iter().enumerate() {
                index.entry((row.parent, row.arm)).or_default().0.push(i);
            }
            let components = self.component_regions();
            for (i, row) in self.regions.iter().enumerate() {
                if !components[i] {
                    index.entry((row.parent, row.arm)).or_default().1.push(i);
                }
            }
            for (i, row) in self.component_uses.iter().enumerate() {
                index.entry((row.parent, row.arm)).or_default().2.push(i);
            }
            for (i, row) in self.component_slots.iter().enumerate() {
                index.entry((row.parent, row.arm)).or_default().3.push(i);
            }
            index
        });
        children.get(&(parent, arm)).unwrap_or(&EMPTY)
    }
    pub(crate) fn children(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> (&[usize], &[usize]) {
        let (nodes, regions, _, _) = self.children_all(parent, arm);
        (nodes, regions)
    }

    /// The nodes and regions under a parent, if they are all that it draws. A component use or a
    /// slot beside them draws rows too.
    pub(crate) fn sole_children(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> Option<(&[usize], &[usize])> {
        let (nodes, regions, uses, slots) = self.children_all(parent, arm);
        (uses.is_empty() && slots.is_empty()).then_some((nodes, regions))
    }

    /// Whether an element of the root view holds this region and nothing else.
    pub(crate) fn only_region(&self, parent: exact_plan::NodesId, id: usize) -> bool {
        self.sole_children(Some(parent), None) == Some((&[], &[id]))
    }

    pub(crate) fn empty_arm(&self, arm: ArmsId) -> bool {
        let (nodes, regions, uses, slots) = self.children_all(None, Some(arm));
        nodes.is_empty() && regions.is_empty() && uses.is_empty() && slots.is_empty()
    }

    pub(crate) fn uses_at(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> impl Iterator<Item = (usize, &exact_plan::ComponentUsesRow)> {
        self.children_all(parent, arm)
            .2
            .iter()
            .map(|i| (*i, &self.component_uses[*i]))
    }
    /// Reached slots in declaration order, with their runtime index and plan id.
    pub(crate) fn local_slots(&self, owner: exact_plan::ArmsId) -> &[(usize, u32)] {
        let by_arm = self.facts.local_slots.get_or_init(|| {
            let mut by_arm = HashMap::new();
            for (i, &id) in crate::resource::slots(self).iter().enumerate() {
                if let Some(arm) = self.slots[id as usize].owner {
                    by_arm.entry(arm).or_insert_with(Vec::new).push((i, id));
                }
            }
            by_arm
        });
        by_arm.get(&owner).map_or(&[], Vec::as_slice)
    }
    pub(crate) fn slots_at(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> impl Iterator<Item = (usize, &exact_plan::ComponentSlotsRow)> {
        self.children_all(parent, arm)
            .3
            .iter()
            .map(|i| (*i, &self.component_slots[*i]))
    }
    pub(crate) fn nodes_at(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> impl Iterator<Item = (usize, exact_plan::NodesRow)> + '_ {
        self.children(parent, arm)
            .0
            .iter()
            .map(|i| (*i, self.node(exact_plan::NodesId(*i as u32))))
    }
    pub(crate) fn regions_at(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<exact_plan::ArmsId>,
    ) -> impl Iterator<Item = (usize, &exact_plan::RegionsRow)> {
        self.children(parent, arm)
            .1
            .iter()
            .map(|i| (*i, &self.regions[*i]))
    }
}

impl Deref for Plan<'_> {
    type Target = exact_plan::Plan;
    fn deref(&self) -> &exact_plan::Plan {
        self.plan
    }
}
