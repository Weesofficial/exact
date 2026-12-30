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

mod routing;
mod tree;
pub(crate) use routing::{RouteArms, RouterCache};
pub(crate) use tree::Place;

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
    /// The source map and the app's directory, for the places that a refusal names.
    pub(crate) places: Option<(&'p contract::SourceMap, &'p std::path::Path)>,
    pub(crate) event_fields: Option<&'p contract_lower::EventFields>,
    pub(crate) expansions: Option<&'p contract_lower::Expansions>,
    pub(crate) moved: Option<&'p crate::known_values::Moved>,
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

    pub(crate) fn is_whole(&self) -> bool {
        self.selected.is_none()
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

type Children = (Vec<usize>, Vec<usize>, Vec<usize>, Vec<usize>);
type ChildrenIndex = BTreeMap<(Option<exact_plan::NodesId>, Option<ArmsId>), Children>;

/// What the places of the rows alone decide. The plan of one page keeps every row in its place, so
/// all pages share it.
#[derive(Default)]
struct Places {
    route_table: OnceLock<exact_route::Table>,
    route_index: OnceLock<exact_route::PatternIndex>,
    children: OnceLock<ChildrenIndex>,
    slot_callers: OnceLock<HashMap<ArmsId, ComponentUsesId>>,
    /// The arms that no loop repeats.
    single_arms: OnceLock<Vec<bool>>,
    keyed_fills: OnceLock<BTreeSet<ComponentDefsId>>,
}

impl ViewIndex {
    /// The index of a page's own plan (`page_data`).
    pub(crate) fn of_page(&self) -> Arc<Self> {
        Arc::new(Self {
            places: self.places.clone(),
            ..Self::default()
        })
    }
}

#[derive(Default)]
pub(crate) struct ViewIndex {
    pub(crate) asset_sources: OnceLock<crate::assets::SourceIndex>,
    pub(crate) url_prelude: [OnceLock<String>; 2],
    pub(crate) has_navigate_handler: OnceLock<bool>,
    pub(crate) has_href: OnceLock<bool>,
    pub(crate) split_ranges_only: OnceLock<bool>,
    pub(crate) opens_unmatched: OnceLock<bool>,
    pub(crate) route_hash: OnceLock<String>,
    pub(crate) unowned_scope: OnceLock<String>,
    pub(crate) native_route: OnceLock<crate::native_route::Invariants>,
    places: Arc<Places>,
    pub(crate) failures: OnceLock<crate::resource::sources::Failures>,
    pub(crate) changing_regions: OnceLock<bool>,
    pub(crate) constant_guards: OnceLock<Vec<(u32, usize)>>,
    pub(crate) fns: OnceLock<crate::expr::fns::Bodies>,
    pub(crate) every_page_lists: OnceLock<bool>,
    /// What each page reaches when none has a validator of its own.
    pub(crate) reached: OnceLock<Arc<crate::active::Reached>>,
    session_fieldset: OnceLock<bool>,
    /// Whether the window scrolls a page of the app, and whether one has a header.
    pub(crate) page_scroll: OnceLock<(bool, bool)>,
    pub(crate) dialog_rows: OnceLock<crate::commands::DialogRows>,
    baked_arms: OnceLock<BTreeMap<exact_plan::RegionsId, usize>>,
    pub(crate) row_labels:
        OnceLock<BTreeMap<exact_plan::NodesId, crate::resource::range_rows::ButtonLabel>>,
}

pub(crate) type NumberChecks = OnceCell<Option<HashSet<crate::visit_writes::finite_writes::Site>>>;

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) anchor_rows: OnceCell<Option<BTreeSet<ArmsId>>>,
    pub(crate) fixed_ancestors: OnceCell<BTreeSet<NodesId>>,
    pub(crate) replies: crate::live_replies::Replies,
    pub(crate) early_input: OnceCell<Arc<crate::control::admission::Admission>>,
    pub(crate) early_presses: OnceCell<crate::control::large_presses::Presses>,
    pub(crate) drawings: crate::drawing::Drawings,
    pub(crate) worlds: crate::world::Worlds,
    pub(crate) tooltips: contract::TooltipSettings,
    pub(crate) mounted_refs: bool,
    pub(crate) shortcuts: Option<crate::shortcuts::Policy>,
    pub(crate) command_key: Cell<bool>,
    pub(crate) modules: crate::modules::Modules,
    pub(crate) app_module: crate::app_data::esm::AppModule,
    pub(crate) motion: crate::motion::Motion,
    pub(crate) media: crate::media::Media,
    pub(crate) web_tools: OnceCell<Result<crate::webmcp::Offered, String>>,
    pub(crate) development: bool,
    pub(crate) test_hooks: bool,
    pub(crate) id_declarations: OnceCell<crate::projection::props::idref::Declarations>,
    pub(crate) grouped_parts: OnceCell<BTreeMap<usize, crate::grouped::Part>>,
    argument_proofs: Cell<Option<Box<Facts>>>,
    pub(crate) dialog_copies: OnceCell<Arc<crate::projection::props::idref::ComponentCopies>>,
    pub(crate) part_rules: RefCell<BTreeSet<String>>,
    pub(crate) custom_properties: OnceCell<bool>,
    pub(crate) split_custom_writer: OnceCell<bool>,
    pub(crate) slider_css: OnceCell<String>,
    pub(crate) dims_alike: OnceCell<bool>,
    pub(crate) materials: RefCell<BTreeSet<String>>,
    pub(crate) dialog_row_ids: RefCell<BTreeMap<usize, String>>,
    pub(crate) dialog_row_handlers: RefCell<BTreeSet<u32>>,
    pub(crate) scoped_dialog: Cell<bool>,
    pub(crate) unscoped_dialog: Cell<bool>,
    pub(crate) tab_keys: crate::tab_keys::Selection,
    pub(crate) action_clock: OnceCell<bool>,
    focus_paths: OnceCell<BTreeSet<HandlersId>>,
    pub(crate) wall_fields: OnceCell<BTreeSet<String>>,
    pub(crate) option_lines: OnceCell<BTreeSet<usize>>,
    pub(crate) formats: OnceCell<BTreeSet<crate::formats::Form>>,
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
    /// Lists whose lowered keys or rows read a position.
    pub(crate) index_reads: RefCell<BTreeSet<RegionsId>>,
    pub(crate) parent_keys: RefCell<BTreeSet<RegionsId>>,
    /// Fields read from each enclosing row. A whole-row read records None.
    pub(crate) outer_item_reads: RefCell<BTreeMap<(RegionsId, RegionsId), BTreeSet<Option<u64>>>>,
    pub(crate) route_inputs: BTreeSet<usize>,
    pub(crate) view_each: Cell<bool>,
    pub(crate) multiple_lists: OnceCell<bool>,
    pub(crate) inline_arms: OnceCell<bool>,
    /// Whether `each` takes the start of the row key as its first argument, in every call of a view.
    pub(crate) each_prefix: Cell<bool>,
    pub(crate) indexed_lists: OnceCell<bool>,
    pub(crate) viewport_lists: OnceCell<bool>,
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
    pub(crate) leaving: Cell<crate::leaving::Held>,
    /// View emission found cached rows or mounted scopes that need rollback.
    pub(crate) cache_journal: Cell<bool>,
    pub(crate) binding_only: Cell<bool>,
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
    pub(crate) derive_functions: RefCell<BTreeMap<u32, crate::derive::DeriveEntry>>,
    pub(crate) shared_derives: RefCell<HashMap<(Code, TypesId, bool), u32>>,
    /// The place among the page's functions of each `fn` body it prints once and calls.
    pub(crate) shared_fns: OnceCell<Vec<Option<usize>>>,
    /// The constant lists that a page prints once and names, each at its place.
    pub(crate) shared_lists: OnceCell<Vec<crate::expr::fns::ConstantList>>,
    pub(crate) printed_fns: RefCell<crate::expr::fns::Printed>,
    pub(crate) action_functions: RefCell<BTreeMap<u32, String>>,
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
    pub(crate) route_arms: RouteArms,
    /// This page's markup holds no popover that hears `toggle`, though it can show one later.
    pub(crate) late_popovers: bool,
    /// The routes whose views this page leaves out. A link to one loads its document.
    pub(crate) undrawn_routes: BTreeSet<String>,
    /// The route-name arms that each route selects, for a live page beside documents.
    pub(crate) route_selections: OnceCell<Vec<Option<std::collections::BTreeMap<u32, usize>>>>,
    /// A cold document needs URL reads, but has not activated the navigation session.
    pub(crate) cold_region: Option<ColdRegion>,
    pub(crate) route_href: Cell<bool>,
    pub(crate) fragment_href: Cell<bool>,
    pub(crate) route_encode: Cell<bool>,
    pub(crate) embed_non_doc: Cell<bool>,
    pub(crate) href_writes: OnceCell<BTreeMap<u32, Vec<exact_plan::Code>>>,
    pub(crate) reached: OnceCell<Arc<crate::active::Reached>>,
    local_slots: OnceCell<HashMap<exact_plan::ArmsId, Vec<(usize, u32)>>>,
    conditional_mutations: OnceCell<BTreeMap<u32, usize>>,
    /// Slots a handler's action writes (`active::writable`).
    pub(crate) writable: OnceCell<BTreeSet<u32>>,
    pub(crate) changing_slots: OnceCell<BTreeSet<u32>>,
    pub(crate) delayed_slots: OnceCell<Vec<bool>>,
    pub(crate) length_stops: OnceCell<crate::bindings::stops::Stops>,
    pub(crate) color_literals: RefCell<BTreeMap<u32, crate::option_color::Literals>>,
    pub(crate) fixed_values: RefCell<BTreeMap<(u32, u32), Option<exact_plan::Value>>>,
    pub(crate) bodies: Cell<crate::active::Bodies>,
    pub(crate) slot_reads: RefCell<BTreeMap<(u32, u32), BTreeSet<u32>>>,
    pub(crate) derive_checks: OnceCell<Vec<crate::derive::BodyChecks>>,
    pub(crate) validation_writes: OnceCell<BTreeSet<u32>>,
    /// Whether any reachable code does arithmetic (`resource::guarded`).
    pub(crate) guarded: Rc<OnceCell<bool>>,
    /// The same for the whole plan, whatever this page selects. The probes of image sources share it.
    pub(crate) artwork_guarded: Rc<OnceCell<bool>>,
    pub(crate) finite_writes: NumberChecks,
    pub(crate) effects: Rc<RefCell<HashMap<exact_plan::Code, crate::derive::Effects>>>,
    pub(crate) app_id: Option<String>,
    pub(crate) commands: OnceCell<crate::commands::Selection>,
    pub(crate) controlled: OnceCell<bool>,
    pub(crate) direct_form: OnceCell<bool>,
    pub(crate) login_forms: OnceCell<crate::control::submit::Logins>,
    pub(crate) scalar_fallback: OnceCell<bool>,
    mouse_record: OnceCell<bool>,
    mouse_offsets: OnceCell<bool>,
    pub(crate) derive_transaction: OnceCell<bool>,
    pub(crate) dynamic_setter: Cell<bool>,
    pub(crate) changing_mode: OnceCell<bool>,
    pub(crate) mode_literals: RefCell<BTreeMap<(u32, u32), Option<String>>>,
    pub(crate) mode_tuples: RefCell<BTreeMap<u32, crate::mode::Tuples>>,
    pub(crate) window_pins: OnceCell<bool>,
    pub(crate) list_windows: OnceCell<BTreeMap<usize, crate::list_window::Window>>,
    pub(crate) window_regions: OnceCell<BTreeSet<usize>>,
    pub(crate) outlet_key: OnceCell<Option<exact_plan::Code>>,
    pub(crate) ink_boundaries: OnceCell<Result<Arc<Vec<crate::mode::Ink>>, String>>,
    pub(crate) local_actions: bool,
    pub(crate) mounted_turn: bool,
    pub(crate) live_length: bool,
    pub(crate) dead_length_arms: Rc<OnceCell<BTreeSet<exact_plan::ArmsId>>>,
    pub(crate) height_drag: OnceCell<crate::height_drag::Checked>,
    disabled_fieldsets: OnceCell<BTreeSet<u32>>,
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
    pub(crate) split_navigation: bool,
    pub(crate) joined: OnceCell<bool>,
    pub(crate) keyed_stack: OnceCell<bool>,
    pub(crate) keys_match: OnceCell<bool>,
    pub(crate) has_tabpanel: OnceCell<bool>,
    pub(crate) page_in_flow: OnceCell<bool>,
    pub(crate) pane_frames: OnceCell<bool>,
    pub(crate) covering_css: OnceCell<String>,
    pub(crate) route_ops: OnceCell<crate::routes::Operations>,
    pub(crate) scroll_retention: OnceCell<bool>,
    pub(crate) indexed: Rc<OnceCell<bool>>,
    pub(crate) url_input: Rc<[OnceCell<Option<crate::url_inputs::Input>>; 2]>,
    viewport_reads: Rc<OnceCell<exact_plan_analysis::viewport_reads::Declared>>,
    pub(crate) route_options: crate::routes::codec::Options,
    pub(crate) wake_door: OnceCell<String>,
    /// Single-session transactional route-template splitting.
    pub(crate) tx_split: bool,
    /// The opening address can select a different view from the published one.
    pub(crate) variable_address: bool,
    /// Mounted views whose scroll paths must resolve before the first patch.
    pub(crate) scroll_keys: BTreeSet<exact_core_engine::SsrViewId>,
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
    pub(crate) templates: Arc<BTreeMap<String, crate::projection::props::artwork::Symbol>>,
    pub(crate) image_sources:
        RefCell<HashMap<(Option<ArmsId>, Code), crate::projection::props::artwork::Sources>>,
    pub(crate) live_images: RefCell<HashMap<(Option<ArmsId>, Code), bool>>,
    /// Whether the app's data names a symbol.
    pub(crate) data_symbols: bool,
}

/// Content-hashed, reference-counted map of folded constant root derives (`O(1)` clone and key).
#[derive(Clone, Default)]
pub(crate) struct ConstantDerives {
    map: Arc<BTreeMap<u32, String>>,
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
            map: Arc::new(map),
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
    pub(crate) fn append_actions(&self, js: &mut String) {
        for body in self.action_functions.borrow().values() {
            js.push_str(body);
        }
    }

    /// Whether the documents themselves compile WebAssembly, so that their policy must admit it.
    pub(crate) fn links_wasm(&self) -> bool {
        self.motion.links_wasm() || self.app_module.links_wasm() || self.worlds.links_wasm()
    }

    pub(crate) fn worker(&self) -> impl Fn() -> Self + Send + Sync + use<> {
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
            tab_keys,
            route_options,
            app_id,
            tx_split,
            release_single_session,
            asset_dims,
            asset_urls,
            templates,
            data_symbols,
            view,
        )
    }

    fn share_view_with(&self, target: &mut Self) {
        target.replies.clone_from(&self.replies);
        target.asset_dims.clone_from(&self.asset_dims);
        target.asset_urls.clone_from(&self.asset_urls);
        target.templates.clone_from(&self.templates);
        target.data_symbols = self.data_symbols;
        target.app_module.clone_from(&self.app_module);
        target.test_hooks = self.test_hooks;
        target.route_options.clone_from(&self.route_options);
        target.app_id.clone_from(&self.app_id);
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
        target.route_arms = (*self.route_arms).clone().into();
        target.late_popovers = self.late_popovers;
        target.undrawn_routes = self.undrawn_routes.clone();
        target.tab_keys = self.tab_keys.clone();
        target.cold_region = self.cold_region.clone();
        target.split_navigation = self.split_navigation;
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

/// What the emission of one part of a view adds to the page's [`Facts`]. A fact that emission writes
/// belongs in this list, and one that it reads belongs in [`Plan::view_worker`].
macro_rules! view_worker_delta {
    (flags: $($flag:ident),+; maps: $($map:ident: $ty:ty),+ $(,)?) => {
        pub(crate) struct ViewWorkerDelta {
            $($flag: bool,)+
            $($map: $ty,)+
            expr_helpers: crate::expr::Helpers,
            fixed_buttons: Option<bool>,
            local_insets: u32,
            outer_item_reads: BTreeMap<(RegionsId, RegionsId), BTreeSet<Option<u64>>>,
            live_rows: crate::projection::nodes::LiveRows,
            commands: [bool; 3],
        }

        impl Facts {
            /// Take what the last part added, so that the next one starts without it.
            pub(crate) fn take_view_worker_delta(&self) -> ViewWorkerDelta {
                self.shared_derives.borrow_mut().clear();
                ViewWorkerDelta {
                    $($flag: self.$flag.take(),)+
                    $($map: self.$map.take(),)+
                    expr_helpers: self.expr_helpers.take(),
                    fixed_buttons: self.fixed_buttons.take(),
                    local_insets: self.local_insets.take(),
                    outer_item_reads: self.outer_item_reads.take(),
                    live_rows: self.live_rows.take(),
                    commands: (self.commands.get())
                        .map_or_else(Default::default, crate::commands::Selection::take_lowered),
                }
            }

            pub(crate) fn merge_view_worker_delta(&self, delta: ViewWorkerDelta) {
                $(self.$flag.set(self.$flag.get() | delta.$flag);)+
                $(self.$map.borrow_mut().extend(delta.$map);)+
                self.expr_helpers
                    .set(self.expr_helpers.get().union(delta.expr_helpers));
                if let Some(live) = delta.fixed_buttons {
                    let known = self.fixed_buttons.get().unwrap_or(false);
                    self.fixed_buttons.set(Some(known || live));
                }
                self.local_insets
                    .set(self.local_insets.get() | delta.local_insets);
                let mut reads = self.outer_item_reads.borrow_mut();
                for (lists, fields) in delta.outer_item_reads {
                    reads.entry(lists).or_default().extend(fields);
                }
                self.live_rows.borrow_mut().include(delta.live_rows);
                if let Some(commands) = self.commands.get() {
                    commands.include_lowered(delta.commands);
                }
            }
        }
    };
}

view_worker_delta! {
    flags:
        expr_finite, list_maximum, view_each, covered_regions, member_collection, member_version,
        visit_resource_inputs, route_href, fragment_href, route_encode, dynamic_setter,
        transition_css, container_units, emitted_press_haptic, scoped_dialog, unscoped_dialog,
        range_selection, fixed_text_range, range_prior, filtered_text, filtered_rows, route_blur,
        cache_journal, command_key, scalar_decoder, array_decoder;
    maps:
        compared_rows: BTreeMap<usize, Vec<usize>>,
        display_rows: BTreeSet<usize>,
        part_rules: BTreeSet<String>,
        materials: BTreeSet<String>,
        index_reads: BTreeSet<RegionsId>,
        parent_keys: BTreeSet<RegionsId>,
        derive_functions: BTreeMap<u32, crate::derive::DeriveEntry>,
        printed_fns: crate::expr::fns::Printed,
        action_functions: BTreeMap<u32, String>,
}

#[derive(Clone)]
pub(crate) struct ColdRegion {
    pub(crate) prelude: String,
    pub(crate) has_url: bool,
    pub(crate) module_url: bool,
    pub(crate) slots: Vec<u32>,
}

pub(crate) use exact_plan_analysis::arguments::stack_effect;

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

    pub(crate) fn stack_effect(
        &self,
        ins: &exact_plan::bytecode::Instruction,
    ) -> Option<(usize, bool)> {
        stack_effect(self, ins)
    }

    /// The place that the source map knows for a statement of an action.
    pub(crate) fn authored_place(&self, action: exact_plan::ActionsId, pc: usize) -> usize {
        let moved = self.moved.and_then(|moved| moved.get(&(action, pc)));
        moved.copied().unwrap_or(pc)
    }

    pub(crate) fn new(plan: &'p exact_plan::Plan) -> Self {
        Self::with_facts(plan, Facts::default())
    }

    pub(crate) fn with_facts(plan: &'p exact_plan::Plan, facts: Facts) -> Self {
        Plan {
            plan,
            idref_sources: None,
            places: None,
            event_fields: None,
            expansions: None,
            moved: None,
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
    pub(crate) fn with_argument_proof<T>(&self, check: impl FnOnce(&Plan) -> T) -> T {
        let cache = &self.facts.argument_proofs;
        let mut facts = cache.take().unwrap_or_else(|| {
            #[cfg(test)]
            crate::census::record_visit(&self.facts.publication_work.argument_plans);
            Box::new(Facts {
                guarded: self.facts.artwork_guarded.clone(),
                #[cfg(test)]
                publication_work: self.facts.publication_work.clone(),
                ..Facts::default()
            })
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
        plan.facts.templates.clone_from(&self.facts.templates);
        plan.facts.data_symbols = self.facts.data_symbols;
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
        plan.expansions = self.expansions;
        plan.moved = self.moved;
        plan.places = self.places;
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

    /// Make the plan with which a worker thread emits a part of this page's view as this plan does.
    /// A cache that is not copied here only costs the worker its own computation.
    pub(crate) fn view_worker(&self) -> impl FnOnce() -> Plan<'p> + Send + use<'p> {
        // Each of these scans the whole plan. The page needs them too, so it scans once for all.
        crate::control::admission::for_plan(self);
        crate::active::reached(self);
        crate::commands::selected(self);
        crate::routes::joined(self);
        crate::visit_writes::finite_writes::prepare(self);
        crate::resource_heading::outlet_key(self);
        crate::bindings::dead_length_arms(self);
        let page = &self.facts;
        page.ink_boundaries
            .get_or_init(|| crate::mode::ink_reach(self).map(Arc::new));

        let base = page.worker();
        let Self {
            plan,
            idref_sources,
            places,
            event_fields,
            expansions,
            moved,
            timers,
            ..
        } = *self;
        let early_input = page.early_input.clone();
        let reached = page.reached.clone();
        let commands = page.commands.clone();
        let (joined, keyed_stack) = (page.joined.clone(), page.keyed_stack.clone());
        let guarded = OnceCell::clone(&page.guarded);
        let finite_writes = page.finite_writes.clone();
        let outlet_key = page.outlet_key.clone();
        let dead_length_arms = OnceCell::clone(&page.dead_length_arms);
        let ink_boundaries = page.ink_boundaries.clone();
        let (flat_view, each_prefix) = (page.flat_view.clone(), page.each_prefix.clone());
        let (binding_graph, derive_cache) = (page.binding_graph.clone(), page.derive_cache.clone());
        let embed_non_doc = page.embed_non_doc.clone();
        let (local_actions, mounted_turn) = (page.local_actions, page.mounted_turn);
        let (live_length, late_popovers) = (page.live_length, page.late_popovers);
        let (variable_address, split_navigation) = (page.variable_address, page.split_navigation);
        let route_inputs = page.route_inputs.clone();
        let route_arms = (*page.route_arms).clone();
        let undrawn_routes = page.undrawn_routes.clone();
        let scroll_keys = page.scroll_keys.clone();
        let tx_constant_derives = page.tx_constant_derives.clone();
        let dialog_row_ids = page.dialog_row_ids.clone();
        let dialog_row_handlers = page.dialog_row_handlers.clone();
        let dialog_copies = page.dialog_copies.clone();
        move || {
            let facts = Facts {
                early_input,
                reached,
                commands,
                joined,
                keyed_stack,
                guarded: Rc::new(guarded),
                finite_writes,
                outlet_key,
                dead_length_arms: Rc::new(dead_length_arms),
                ink_boundaries,
                flat_view,
                each_prefix,
                binding_graph,
                derive_cache,
                embed_non_doc,
                local_actions,
                mounted_turn,
                live_length,
                late_popovers,
                variable_address,
                split_navigation,
                route_inputs,
                route_arms: route_arms.into(),
                undrawn_routes,
                scroll_keys,
                tx_constant_derives,
                dialog_row_ids,
                dialog_row_handlers,
                dialog_copies,
                ..base()
            };
            Plan {
                idref_sources,
                places,
                event_fields,
                expansions,
                moved,
                timers,
                ..Plan::with_facts(plan, facts)
            }
        }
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
        // These read the plan alone, never what a route selects from it or publishes without.
        out.facts.effects.clone_from(&source.facts.effects);
        out.facts.indexed.clone_from(&source.facts.indexed);
        out.facts
            .artwork_guarded
            .clone_from(&source.facts.artwork_guarded);
        out.facts.url_input.clone_from(&source.facts.url_input);
        out.facts
            .viewport_reads
            .clone_from(&source.facts.viewport_reads);
        out.facts.tx_split = source.facts.tx_split;
        out.facts.release_single_session = source.facts.release_single_session;
        out.facts
            .tx_constant_derives
            .clone_from(&source.facts.tx_constant_derives);
        out.expansions = source.expansions;
        out.moved = source.moved;
        out.places = source.places;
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

    /// The actions that a turn runs without an event of the page or a timer: those of the
    /// mutations' replies, of the commands' results, of the tools that the page offers and of the
    /// events of packages.
    pub(crate) fn eventless_actions(&self) -> impl Iterator<Item = ActionsId> + '_ {
        self.mutations
            .iter()
            .filter_map(|m| m.then)
            .chain(self.mutation_failures.iter().map(|row| row.action))
            .chain(self.result_actions())
            .chain(crate::webmcp::actions(self))
            .chain(self.module_events.iter().map(|e| e.action))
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

    pub(crate) fn uses_mouse_offsets(&self) -> bool {
        *self
            .facts
            .mouse_offsets
            .get_or_init(|| self.handlers.iter().any(|h| self.reads_mouse_offsets(&h)))
    }

    /// A split session keeps the opening document's listeners when it mounts another route.
    pub(crate) fn session_fieldset(&self, census: &crate::census::Census) -> bool {
        if self.facts.tx_split || census.split_regions {
            *self
                .facts
                .view
                .session_fieldset
                .get_or_init(|| !self.selection().disabled_fieldsets().is_empty())
        } else {
            !self.disabled_fieldsets().is_empty()
        }
    }

    pub(crate) fn disabled_fieldsets(&self) -> &BTreeSet<u32> {
        self.facts.disabled_fieldsets.get_or_init(|| {
            use crate::projection::props;
            self.view_nodes()
                .filter(|(id, node)| {
                    node.node_type == exact_kernel_style::NodeType::View as u8
                        && props::direct(self, *id, PropId::SemanticTag) == Some("fieldset")
                        && props::binding(self, *id, PropId::Disabled).is_some_and(|b| {
                            scalar_literal(self, b.expr) != Some(Value::Bool(false))
                        })
                        && crate::regions::emitted_node(self, node)
                })
                .map(|(id, _)| id as u32)
                .collect()
        })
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
        &self.declared_viewports().all
    }

    pub(crate) fn viewport_reads_by_resource(
        &self,
    ) -> &BTreeMap<exact_plan::ResourcesId, exact_plan_analysis::viewport_reads::Reads> {
        &self.declared_viewports().each
    }

    fn declared_viewports(&self) -> &exact_plan_analysis::viewport_reads::Declared {
        self.facts.viewport_reads.get_or_init(|| {
            #[cfg(test)]
            crate::census::record_visit(&self.facts.publication_work.viewport_analyses);
            exact_plan_analysis::viewport_reads::Declared::of(self)
        })
    }

    pub(crate) fn boot(&self, url: &str) -> Result<DevStyleSnapshot, Box<exact_diag::Diagnostic>> {
        self.boot_document(url, false)
    }

    pub(crate) fn boot_document(
        &self,
        url: &str,
        ordinals: bool,
    ) -> Result<DevStyleSnapshot, Box<exact_diag::Diagnostic>> {
        self.settle(url, &[], ordinals)
    }

    /// The page as a reader of another language opens it.
    pub(crate) fn boot_in(
        &self,
        url: &str,
        locale: &exact_plan::LocalesRow,
    ) -> Result<DevStyleSnapshot, Box<exact_diag::Diagnostic>> {
        let locale = exact_plan::Value::str(self.str(locale.name));
        let slots: Vec<_> = crate::texts::writes(self)
            .map(|id| (self.str(self.slots[id as usize].name), locale.clone()))
            .collect();
        self.settle(url, &slots, false)
    }

    fn settle(
        &self,
        url: &str,
        slots: &[(&str, exact_plan::Value)],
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
        project_document(index, url, routes, slots, ordinals).map_err(unsupported)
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

    pub(crate) fn action_targets(&self, pending: Vec<ActionsId>) -> Vec<ActionsId> {
        let mut targets = Vec::new();
        self.visit_actions(pending, |id, _| targets.extend(id));
        targets
    }

    /// Visit each action body once, and each argument a caller binds to an action prop.
    /// The id belongs to the action. Bound arguments have none.
    pub(crate) fn visit_actions(
        &self,
        mut pending: Vec<ActionsId>,
        mut emit: impl FnMut(Option<ActionsId>, Code),
    ) {
        let mut seen = BTreeSet::new();
        while let Some(action) = pending.pop() {
            if !seen.insert(action.0) {
                continue;
            }
            if let Some((def, slot)) = self.component_action_prop(action) {
                let frames = self
                    .component_use_frames
                    .iter()
                    .filter(|f| self.component_use(f.use_id).def == def);
                for id in frames.filter_map(|f| f.action_args.iter().nth(slot as usize)) {
                    let passed = self.component_use_action(id);
                    for arg in passed.curried.iter() {
                        emit(None, self.arg(arg).expr);
                    }
                    pending.push(passed.target);
                }
            } else {
                let body = self.action(action).body;
                emit(Some(action), body);
                let bytes = self.code(body);
                if bytes.contains(&(Opcode::CallActionProp as u8)) {
                    let calls = exact_plan::bytecode::instructions(bytes).map(Result::unwrap);
                    pending.extend(
                        calls
                            .filter(|i| i.op == Opcode::CallActionProp)
                            .map(|i| ActionsId(i.args[0] as u32)),
                    );
                }
            }
        }
    }

    /// Whether the page's markup can hold a popover that hears `toggle`, which a reader can open
    /// before the script runs. One that the script creates starts closed.
    pub(crate) fn popover_toggles(&self) -> bool {
        !self.facts.late_popovers
            && self.view_nodes().any(|(site, node)| {
                crate::events::handles(self, &node, exact_plan::EventKind::Toggle)
                    && crate::projection::props::has_prop(self, site, PropId::Popover)
                    && crate::regions::emitted_node(self, &node)
            })
    }

    pub(crate) fn view_handlers(
        &self,
    ) -> impl Iterator<Item = std::borrow::Cow<'_, HandlersRow>> + '_ {
        self.view_nodes()
            .flat_map(move |(_, node)| node.handlers.iter().map(move |id| self.handler(id)))
    }
    pub(crate) fn conditional_mutations(&self) -> &BTreeMap<u32, usize> {
        self.facts.conditional_mutations.get_or_init(|| {
            self.mutations
                .iter()
                .enumerate()
                .filter(|(_, m)| self.slot(m.slot).owner.is_some())
                .map(|(i, m)| (m.slot.0, i))
                .collect()
        })
    }

    // An arm owns the observer. The mutation table already supplies the single
    // value for its lifetime, including assignment and reply rollback.
    pub(crate) fn instance_value(&self, id: u32) -> bool {
        self.slots[id as usize].owner.is_some()
            && self
                .conditional_mutations()
                .get(&id)
                .is_none_or(|&i| self.mutation_status(i).is_some())
    }

    /// Whether any mutation keeps a result for each instance of its component.
    pub(crate) fn repeated_mutations(&self) -> bool {
        self.conditional_mutations()
            .values()
            .any(|&i| self.mutation_status(i).is_some())
    }

    /// Earlier slots have known timing. A forward read waits for the declarations
    /// to finish, except for the router, whose value comes from the opening URL.
    pub(crate) fn delayed_slot(&self, id: usize) -> bool {
        self.facts.delayed_slots.get_or_init(|| {
            let mut delayed = Vec::with_capacity(self.slots.len());
            for slot in &self.slots {
                if slot.owner.is_some() || slot.late {
                    delayed.push(!crate::resource::sources::constant(self, slot));
                    continue;
                }
                let mut waits = false;
                // The walk enters derives. One that reads only static data is ready at once.
                crate::active::visit(self, vec![slot.init], |ops, _| {
                    waits |= ops.iter().any(|op| match op.op {
                        Opcode::LoadSlot => {
                            let input = op.args[0] as usize;
                            self.router.is_none_or(|r| r.0 as usize != input)
                                && (input >= delayed.len() || delayed[input])
                        }
                        // The keyboard has an inline startup value.
                        Opcode::LoadResource => {
                            self.str(self.resources[op.args[0] as usize].name)
                                != exact_plan::page::KEYBOARD
                        }
                        op => crate::active::reads_resource(op),
                    });
                });
                delayed.push(waits);
            }
            delayed
        })[id]
    }

    // In a wide session, materializing read() for each new local copies hundreds
    // of unrelated values. Only inline defaults where the session owns the slots.
    pub(crate) fn direct_local_defaults(&self) -> bool {
        self.facts.release_single_session
            && !self.facts.tx_split
            && crate::resource::slots(self).len() >= 512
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
}

impl Deref for Plan<'_> {
    type Target = exact_plan::Plan;
    fn deref(&self) -> &exact_plan::Plan {
        self.plan
    }
}
