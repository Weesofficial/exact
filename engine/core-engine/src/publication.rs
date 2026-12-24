use super::*;
use exact_core::scene_names::{HostRow, NodeNumbers};
use exact_core::style_ir::Display;
use exact_core_plan::Site;
use exact_scene::{Font, Item, Kind, Node, Tables, Text, TextColour, TextStyle};

mod structure;

#[cfg(any(
    exact_native,
    exact_host_appkit,
    all(target_os = "linux", not(exact_core_no_std))
))]
type RepeatedSites = core::cell::RefCell<alloc::collections::BTreeMap<u32, Option<(Kind, Site)>>>;

pub(super) struct Sites<const SELECT: u32> {
    // Authored rows never grow. Where the cache is optional, a boxed slice
    // saves the word its pointer needs.
    #[cfg(any(not(exact_native), exact_host_appkit, target_os = "linux"))]
    authored: Vec<(Kind, Site)>,
    #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
    authored: Box<[(Kind, Site)]>,
    clips: Option<&'static exact_core_plan::ClipUnit>,
    #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
    pub(super) repeated: RepeatedSites,
    #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
    repeated: Option<Box<RepeatedSites>>,
    columns: Option<&'static exact_core_plan::ColumnLink>,
    #[cfg(exact_native)]
    native: Option<&'static exact_core_plan::native_tables::NativeTables>,
    #[cfg(exact_native)]
    presentation: exact_core_plan::presentation::Policies,
    pub roots: Vec<SlotId>,
    root_font: bool,
    pub(super) hidden_text: bool,
    pub stacking: bool,
    /// Tracks writes and clone copies of retained stacking inputs during development.
    pub(super) stacking_written: crate::stacking::Written,
    pub(super) plan: exact_core_plan::PlanRef,
    pub(super) keyboard_policy: core::cell::OnceCell<Option<KeyboardPolicy>>,
    #[cfg(feature = "development")]
    unsupported_colours: Vec<(u32, &'static str, String)>,
    pub back_guards: bool,
    pub drawn_bars: bool,
    uikit: bool,
    #[cfg(exact_dynamic_slider_text)]
    slider_text: bool,
    #[cfg(exact_canvas_images)]
    pub portable_symbols: bool,
    #[cfg(exact_native)]
    pub navigation: bool,
    #[cfg(all(exact_native, exact_host_appkit))]
    pub history_policy: bool,
    #[cfg(exact_native)]
    pub dialogs: bool,
    #[cfg(exact_native)]
    pub modal_back: bool,
    #[cfg(all(exact_native, exact_invokers))]
    pub invokers: bool,
    #[cfg(exact_native)]
    pub submit: bool,
    #[cfg(exact_native)]
    pub passwords: Vec<crate::input::fields::Password>,
    #[cfg(exact_native)]
    pub native_views: bool,
    #[cfg(exact_native)]
    pub field_policy: bool,
    #[cfg(exact_native)]
    pub selectable_paragraphs: bool,
    #[cfg(not(exact_core_no_std))]
    pub focus_bubbles: bool,
    #[cfg(exact_native)]
    pub hover: bool,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub key_capture: bool,
    #[cfg(all(exact_native, exact_host_appkit))]
    paste: bool,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub bubbling_keys: alloc::collections::BTreeSet<exact_plan::ActionsId>,
    #[cfg(all(exact_native, exact_host_appkit))]
    pointer: bool,
    #[cfg(exact_native)]
    pub snap: bool,
    #[cfg(exact_native)]
    snap_spacing: bool,
    #[cfg(exact_native)]
    pub reorder: bool,
    #[cfg(exact_native)]
    pub refresh: bool,
    /// Seed: an update in place fails after its first rebuilt row.
    #[cfg(test)]
    pub refuse_after_row: bool,
    /// Seed: a structural revision rebuilds every child of each changed parent.
    #[cfg(test)]
    pub rebuild_siblings: bool,
    /// Seed a needless clone of the stacking map while publishing the original.
    #[cfg(test)]
    pub copy_stacking: bool,
    #[cfg(test)]
    pub repeated_reads: core::cell::Cell<usize>,
    /// Seeds in the structural builder.
    #[cfg(test)]
    pub defects: Defects,
}

/// Defects a structural revision can be seeded with.
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub(super) struct Defects {
    /// It leaves the kept place of each row a splice moved.
    pub unshifted: bool,
    /// It keeps a removed row's entry in the published-row index.
    pub stale_index: bool,
    /// It splices each changed parent's children as one run.
    pub one_splice: bool,
    /// It numbers new siblings and all children of new nodes in reverse order.
    pub misnumbered: bool,
    /// It leaves the created nodes' side rows out of its revision and the kept tables.
    pub drop_fresh_side: bool,
}

pub(super) fn side<R: exact_scene::Side>(sides: &mut exact_scene::Sides, row: R) {
    insert(sides, row, String::new())
}
pub(super) fn insert<R: exact_scene::Side>(sides: &mut exact_scene::Sides, row: R, text: String) {
    R::of_mut(sides).insert(row.key(), (row, text));
}

/// The kind of a control whose plan sets no property word, as the kernel answers it.
pub(super) const UNNAMED_CONTROL: exact_schema::ControlKind = exact_schema::ControlKind::Checkbox;

impl<const SELECT: u32> Sites<SELECT> {
    pub fn new(
        shared: exact_core_plan::PlanRef,
        _uses: &exact_core_plan::Counts,
        links: exact_core_plan::Links,
    ) -> Result<Self, String> {
        let plan = &*shared;
        let stacking =
            SELECT & exact_core_plan::PAINT_ORDER != 0 && exact_core_plan::needs_paint_order(_uses);
        #[cfg(exact_core_no_std)]
        if stacking {
            return Err("paint order needs the kernel's stacking rules, which a product built without the standard library does not link; build the product with the standard library".into());
        }
        let hidden_text = SELECT & links.property_mask & exact_core_plan::HIDDEN_TEXT != 0
            && exact_core_plan::visibility::selected(_uses);
        let order = if links.mounts_scene() {
            exact_core_plan::mount_order(plan, links.regions)
        } else {
            Vec::new()
        };
        let mut authored = Vec::with_capacity(order.len());
        let mut roots = Vec::new();
        for id in order {
            let s = Site::with_styles(plan, id, None, links.clips);
            if s.root {
                roots.push(SlotId::initial(authored.len() as u32));
            }
            authored.push(Self::kind(plan, s, None, hidden_text).map_err(fault)?);
        }
        #[cfg(not(exact_core_no_std))]
        let has = |key: &str| _uses.contains_key(key);
        #[cfg(not(exact_core_no_std))]
        let focus_bubbles = has("handlers.event.focusin") || has("handlers.event.focusout");
        #[cfg(exact_native)]
        let navigation =
            has("prop.navigationKey") || has("prop.navigationBar") || has("prop.navigationScroll");
        // Check for a missing bar during development. A release uses its own plan's links.
        #[cfg(exact_native)]
        debug_assert!(
            SELECT & exact_core_plan::NATIVE_BAR != 0 || !navigation,
            "prop.navigationKey: regenerate the product links with its bar"
        );
        #[cfg(exact_native)]
        let snap = links.native.is_some_and(|n| n.snap.is_some())
            && (has("style.scroll_snap_type") || has("style.scroll_snap_align"));
        #[cfg(exact_native)]
        let reorder = crate::carried::uses_reorder(_uses);
        #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
        let authored = authored.into_boxed_slice();
        Ok(Self {
            clips: links.clips,
            #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
            repeated: Default::default(),
            #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
            repeated: (snap || reorder).then(Box::default),
            columns: links.columns,
            #[cfg(exact_native)]
            native: links.native,
            #[cfg(exact_native)]
            presentation: links
                .native
                .and_then(|n| n.presentation)
                .map(|resolve| resolve(plan, links.styles.map(|s| s.parse)))
                .unwrap_or_default(),
            authored,
            hidden_text,
            roots,
            root_font: SELECT & exact_core_plan::ROOT_FONT != 0
                && exact_core_plan::sets_root_font(_uses),
            stacking,
            stacking_written: Default::default(),
            plan: shared.clone(),
            keyboard_policy: Default::default(),
            #[cfg(feature = "development")]
            unsupported_colours: crate::border::unsupported_colours(plan),
            back_guards: false,
            drawn_bars: false,
            uikit: links.uikit_scene(),
            #[cfg(exact_dynamic_slider_text)]
            slider_text: links.uikit_scene() && exact_core_plan::needs_slider_text(plan),
            #[cfg(exact_canvas_images)]
            portable_symbols: false,
            #[cfg(exact_native)]
            navigation,
            #[cfg(exact_native)]
            modal_back: cfg!(exact_invokers)
                && has("prop.commandfor")
                && exact_core_plan::modal_back_required(plan),
            #[cfg(all(exact_native, exact_invokers))]
            invokers: exact_core_plan::native_tables::uses_invokers(plan),
            #[cfg(all(exact_native, exact_host_appkit))]
            history_policy: has("prop.navigationHistory"),
            #[cfg(exact_native)]
            dialogs: SELECT & exact_core_plan::PROPERTY_WORDS != 0
                && crate::native::needs_dialogs(plan),
            #[cfg(exact_native)]
            submit: false,
            #[cfg(exact_native)]
            passwords: match has("prop.type") {
                true => crate::input::fields::declared::<SELECT>(plan),
                false => Vec::new(),
            },
            #[cfg(exact_native)]
            native_views: has("node.NativeView"),
            #[cfg(exact_native)]
            selectable_paragraphs: links.publishes_selectable_text::<SELECT>(plan, _uses),
            #[cfg(not(exact_core_no_std))]
            focus_bubbles,
            #[cfg(exact_native)]
            field_policy: focus_bubbles
                || has("handlers.event.submit")
                || has("handlers.event.focus")
                || has("handlers.event.blur"),
            #[cfg(exact_native)]
            hover: false,
            #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
            key_capture: _uses.contains_key("handlers.event.keycapture"),
            #[cfg(all(exact_native, exact_host_appkit))]
            paste: has("handlers.event.paste"),
            #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
            bubbling_keys: exact_core_plan::bubbling_keys(plan),
            #[cfg(all(exact_native, exact_host_appkit))]
            pointer: crate::carried::uses_pointer(_uses),
            #[cfg(exact_native)]
            snap,
            #[cfg(exact_native)]
            snap_spacing: snap
                && _uses.keys().any(|k| {
                    k.starts_with("style.scroll_margin_") || k.starts_with("style.scroll_padding_")
                }),
            #[cfg(exact_native)]
            reorder,
            #[cfg(exact_native)]
            refresh: has("handlers.event.refresh") || has("prop.refreshing"),
            #[cfg(test)]
            refuse_after_row: false,
            #[cfg(test)]
            rebuild_siblings: false,
            #[cfg(test)]
            copy_stacking: false,
            #[cfg(test)]
            repeated_reads: Default::default(),
            #[cfg(test)]
            defects: Defects::default(),
        })
    }
    #[cfg(feature = "development")]
    pub(super) fn has_unsupported_colour(&self, decl: u32) -> bool {
        self.unsupported_colours.iter().any(|(d, _, _)| *d == decl)
    }
    pub(super) fn kind(
        plan: &Plan,
        mut s: Site,
        row: Option<&TextNode>,
        hidden_text: bool,
    ) -> Result<(Kind, Site), exact_core::CoreFault> {
        use exact_core::scene_delta::StringProperty::{RoleTokens, Value};
        let missing = exact_core::CoreFault::InvalidPlan;
        let ty = NodeType::from_wire(s.node_type).ok_or(missing)?;
        if const { SELECT & exact_core_plan::HIDDEN_TEXT != 0 }
            && hidden_text
            && matches!(ty, NodeType::Text | NodeType::View)
            && exact_core_plan::visibility::at(plan, exact_plan::NodesId(s.declaration))
        {
            s.hidden = true;
            return Ok((Kind::Box, s));
        }
        // A plan that sets no property word authors no control type and no accessibility
        // role, so its nodes keep the implicit roles of their kinds and a product of one
        // links no table of control kinds. Admission refuses a bare `Control` on
        // `layout.control-metrics`; the native button it admits requires a `type` binding,
        // which is a property word.
        let control = if ty != NodeType::Control {
            None
        } else if SELECT & exact_core_plan::PROPERTY_WORDS != 0 {
            let property = |field| row.map_or(Ok(None), |r| r.properties.owned(field));
            let role = property(RoleTokens)?;
            let has_value = property(Value)?.is_some();
            exact_schema::ControlKind::from_parts(ty, s.control(plan), role.as_deref(), has_value)
        } else {
            Some(UNNAMED_CONTROL)
        };
        let kind = exact_scene::kind_of_schema(ty, control)
            .or_else(|| matches!(ty, NodeType::Image | NodeType::Head).then_some(Kind::Box))
            .ok_or(missing)?;
        Ok((kind, s))
    }
    /// A site's literal control type, read from the plan these sites were made from.
    pub(super) fn control(&self, site: Site) -> Option<&str> {
        site.control(&self.plan)
    }
    #[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
    pub(super) fn button_caption(&self, core: &exact_core::CoreSession, row: &TextNode) -> bool {
        row.layout
            .and_then(|l| l.parent)
            .and_then(|p| self.site(core, p))
            .is_some_and(|(k, _)| k == Kind::Button)
    }

    #[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
    pub(super) fn image_paint(
        &self,
        core: &exact_core::CoreSession,
        row: &TextNode,
        kind: u32,
        ink: Option<[u32; 2]>,
        tint: Option<exact_core_plan::paint::Tint>,
    ) -> Option<exact_core_plan::paint::Tint> {
        use exact_core_plan::paint::Tint;
        if kind != 2 {
            return tint;
        }
        let caption = self.button_caption(core, row);
        // Only a native button face accepts a symbol tint. With no tint,
        // leave the template image to the control, including its pressed state.
        if caption && tint != Some(Tint::Current) {
            tint
        } else {
            match row.layout {
                Some(l) if l.text.role_ink() && ink.is_some() => Some(Tint::Role(l.color as u8)),
                _ => ink.map(Tint::Pair),
            }
        }
    }

    pub(super) fn authored(&self, id: SlotId) -> Option<(Kind, Site)> {
        self.authored.get(id.slot as usize).copied()
    }
    pub(super) fn site(&self, core: &exact_core::CoreSession, id: SlotId) -> Option<(Kind, Site)> {
        self.authored(id)
            .or_else(|| self.repeated_site(core.declaration(id)?))
    }

    /// The whole projection; with `KEYED`, the index of keyed rows a structural revision
    /// reads is kept beside it.
    pub(super) fn project<const KEYED: bool>(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        entries: &routing::Entries,
        numbers: &mut NodeNumbers,
    ) -> Result<Projection, String> {
        let reader = core.reader();
        let mut tables = Tables {
            items: Vec::with_capacity(reader.len() as usize),
            roots: numbers
                .numbers(&reader, self.roots.iter().copied())
                .map_err(fault)?,
            ..Tables::default()
        };
        let mut rows = exact_core::scene_names::PublishedRows::default();
        let mut keyed = Keyed::default();
        let mut stacking = (const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking)
            .then(|| crate::stacking::Stacking::with_capacity(reader.len() as usize));
        let mut stacking_inputs = crate::stacking::Retained::new(&self.stacking_written);
        tables.sides.entries.clone_from(&entries.rows);
        #[cfg(exact_native)]
        let mut navigation = self
            .navigation
            .then(|| crate::native::Navigation::new(&self.plan, self.drawn_bars, self.modal_back));
        #[cfg(exact_native)]
        let mut dialogs = crate::native::Dialogs::default();
        #[cfg(exact_native)]
        let links = self.native.copied();
        for record in numbers.walk(&reader, &self.roots, !entries.rows.is_empty()) {
            let host = record.map_err(fault)?;
            let row_key = host.key.or_else(|| {
                is_split_placeholder(&host.row).then_some(exact_route::PLACEHOLDER_VISIT_BIT)
            });
            if KEYED {
                keyed.walked_with_key(&host, row_key);
            }
            rows.insert(host.row.id, tables.items.len());
            if let Some((outlet, key)) = host.outlet.zip(row_key) {
                if key == exact_route::PLACEHOLDER_VISIT_BIT {
                    for (&visit, (entry, _)) in tables.sides.entries.iter_mut() {
                        if visit & exact_route::PLACEHOLDER_VISIT_BIT != 0 && entry.node == 0 {
                            (entry.node, entry.outlet) = (host.node, outlet);
                        }
                    }
                } else if let Some((entry, _)) = tables.sides.entries.get_mut(&key) {
                    if entry.node == 0 {
                        (entry.node, entry.outlet) = (host.node, outlet);
                    }
                }
            }
            let site_pair = self.site(core, host.row.id).ok_or("missing mounted site")?;
            #[cfg(exact_native)]
            if let Some(tree) = &mut navigation {
                tree.node(&host, site_pair, &self.plan)?;
            }
            #[cfg(exact_native)]
            if SELECT & exact_core_plan::PROPERTY_WORDS != 0 && self.dialogs {
                dialogs.visit(&host, self.has_press(core, host.row.id), links)?;
            }
            if SELECT & exact_core_plan::PAINT_ORDER != 0 {
                if let Some(stacking) = &mut stacking {
                    let (kind, site) = site_pair;
                    let inputs = Self::stacking_inputs(core, &host.row, kind, site);
                    if crate::stacking::can_change(&self.plan, site) {
                        stacking_inputs.insert(host.row.id, inputs);
                    }
                    stacking.visit(inputs);
                }
            }
            #[cfg(exact_native)]
            if self.snap {
                self.snap_row(core, &reader, &host.row, &mut tables.sides);
            }
            tables
                .items
                .push(self.row_with_site(core, host, site_pair, &mut tables.sides)?);
            core.table_work().count(|c| c.sites_projected += 1);
        }
        if !self.plan.route_splits.is_empty() {
            // At most one entry is a pane, and its visit bit sorts it last.
            if let Some((visit, (mut entry, url))) = tables.sides.entries.pop_last() {
                if visit & exact_route::PLACEHOLDER_VISIT_BIT != 0 {
                    structure::unstack_if_absent(&mut entry);
                }
                tables.sides.entries.insert(visit, (entry, url));
            }
        }
        let mut projection = Projection {
            tables,
            rows,
            keyed,
            stacking_inputs: (!stacking_inputs.is_empty())
                .then(|| alloc::rc::Rc::new(stacking_inputs)),
            #[cfg(exact_native)]
            nav: navigation,
            #[cfg(exact_native)]
            dialogs,
        };
        #[cfg(exact_native)]
        self.publish_controls(&mut projection, core, numbers, entries)?;
        let tables = &mut projection.tables;
        self.apply_back_guards(
            core,
            |n| numbers.id(n),
            #[cfg(exact_native)]
            &tables.sides.invocations,
            &mut tables.sides.entries,
        );
        #[cfg(exact_native)]
        if self.reorder {
            self.publish_scene_wide(core, numbers, None, &mut tables.sides);
        }
        if SELECT & exact_core_plan::PAINT_ORDER != 0 {
            if let Some(stacking) = stacking {
                let compared = stacking.publish(tables);
                core.table_work().count(|c| c.entries_compared += compared);
            }
        }
        if tables.items.len() != reader.len() as usize {
            return Err("publish every core node in a rooted scene tree".into());
        }
        Ok(projection)
    }

    pub(super) fn stacking_inputs(
        core: &exact_core_plan::paint::Reader<'_>,
        row: &TextNode,
        kind: Kind,
        site: Site,
    ) -> crate::stacking::Inputs {
        let button = SELECT & exact_core_plan::CARRIED != 0
            && kind == Kind::Button
            && site.node_type == NodeType::Control as u8
            && crate::carried::button_policy(&row.properties);
        crate::stacking::read(core, row, site, button)
    }

    fn keep_paint_order(&self, node: u32, held: &exact_scene::Sides, new: &mut exact_scene::Sides) {
        if const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking {
            let key = u64::from(node);
            if let Some(row) = held.stacking.get(&key) {
                new.stacking.insert(key, row.clone());
            }
        }
    }

    /// The last projection with only the rows the pending delta updates in place rebuilt.
    #[cfg(exact_native)]
    pub(super) fn update(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &mut NodeNumbers,
        last: &Projection,
        mut updates: Vec<TextNode>,
        entries: &routing::Entries,
    ) -> Result<Projection, String> {
        let links = self.native.copied();
        let mut next = last.clone();
        let tables = &mut next.tables;
        core.table_work()
            .count(|c| c.bytes_copied += last.tables.extent().1);
        let reader = core.reader();
        self.add_parents(core, numbers, last, &mut updates);
        for (at, row) in next.rows.changes(updates).map_err(fault)? {
            let node = numbers.number(&reader, row.id).map_err(fault)?;
            let children = core::mem::take(&mut tables.items[at].children);
            tables.sides.remove(exact_scene::Removal::new(
                node.into(),
                exact_scene::Table::Node as u32,
            ));
            let host = HostRow::update(node, row, children).map_err(fault)?;
            if let Some(nav) = &mut next.nav {
                let site = self.site(core, host.row.id).ok_or("missing mounted site")?;
                let update =
                    crate::native::Navigation::extract(node, &host.row, site.1, &self.plan, None)?;
                nav.apply(node, update);
            }
            if SELECT & exact_core_plan::PROPERTY_WORDS != 0 && self.dialogs {
                let pressed = self.has_press(core, host.row.id);
                next.dialogs.visit(&host, pressed, links)?;
            }
            tables.items[at] = self.row(core, host, &mut tables.sides)?;
            self.keep_paint_order(node, &last.tables.sides, &mut tables.sides);
            core.table_work().count(|c| c.sites_projected += 1);
        }
        self.publish_controls(&mut next, core, numbers, entries)?;
        let tables = &mut next.tables;
        self.publish_scene_wide(core, numbers, Some(&tables.items), &mut tables.sides);
        Ok(next)
    }

    /// The rows the pending delta updates, rebuilt beside the last projection without
    /// changing it: each node's record and side rows that differ, ordered as the comparison
    /// of whole projections orders them. `None` for a row that decides or decided a visit's
    /// node or outlet: an entry's node or outlet, and where the product can edit nodes or
    /// change its route (`navigation`), a row with or held as having a key or back action.
    /// A product that can do neither has no visit a row can decide.
    pub(super) fn update_in_place(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        last: &Projection,
        updates: &mut Vec<TextNode>,
        navigation: bool,
        #[cfg(exact_native)] (scene, pushed): (&exact_scene::Snapshot, &BTreeSet<u64>),
    ) -> Result<Option<Staged>, String> {
        #[cfg(exact_native)]
        self.add_parents(core, numbers, last, updates);
        #[cfg(exact_native)]
        if !self.keeps_bars(core, numbers, last, updates, pushed, scene) {
            return Ok(None);
        }
        let Some(stacking_updates) =
            self.check_stacking_updates(core, Some(numbers), last, updates)
        else {
            return Ok(None);
        };
        let reader = core.reader();
        let mut staged = Staged {
            stacking_updates,
            ..Staged::default()
        };
        let mut fresh = exact_scene::Sides::default();
        #[cfg(exact_native)]
        if self.scene_wide() && !self.stage_dependent_rows(core, numbers, last, updates, &mut fresh)
        {
            return Ok(None);
        }
        // `keeps_bars` has refused every visit and every node around one.
        #[cfg(exact_native)]
        let visits_refused = last.nav.is_some();
        #[cfg(not(exact_native))]
        let visits_refused = false;
        let mut stand_in = Vec::new();
        // Keep the scratch tables within one block even for a whole page of edits.
        let mut keys = [0; 64];
        for batch in updates.chunks(keys.len()) {
            for (key, row) in keys.iter_mut().zip(batch) {
                let at = last
                    .rows
                    .index(row.id)
                    .ok_or(exact_core::CoreFault::StaleSlot)
                    .map_err(fault)?;
                let held = &last.tables.items[at];
                let node = held.node.node;
                // Only an existing mount can keep its number without staging a new one.
                if reader.number(row.id) != Some(node) || numbers.held(row.id) != Some(node) {
                    return Ok(None);
                }
                // A keyed row, a back action or an entry's node is the structural builder's.
                let entries = &last.tables.sides.entries;
                if navigation && (navigates(row) || last.keyed.holds(node))
                    || !visits_refused
                        && entries
                            .values()
                            .any(|(e, _)| e.node == node || e.outlet == node)
                {
                    return Ok(None);
                }
                // The record reads only whether the node has children; its children stay.
                stand_in.clear();
                stand_in.extend(held.children.first().copied());
                let host = HostRow::update(node, row.clone(), core::mem::take(&mut stand_in))
                    .map_err(fault)?;
                #[cfg(exact_native)]
                if self.dialogs {
                    let entry = crate::native::Dialogs::entry(
                        &host,
                        self.has_press(core, host.row.id),
                        self.native.copied(),
                    )?;
                    if !last.dialogs.independent(scene, node, Some(&entry)) {
                        return Ok(None);
                    }
                    if let Some(menu) = last.dialogs.menu_for(scene, node, &entry) {
                        side(&mut fresh, menu);
                    }
                    staged.dialog_updates.push((node, entry));
                }
                let built = self.row(core, host, &mut fresh)?;
                stand_in = built.children;
                let record = built.node;
                core.table_work().count(|c| {
                    c.sites_projected += 1;
                    c.entries_compared += 1;
                });
                if record != held.node {
                    // A changed record is published with its children, as the wire carries it.
                    let children = held.children.clone();
                    core.table_work()
                        .count(|c| c.bytes_copied += 4 * children.len() as u64);
                    let node = record;
                    staged.items.push((at, Item { node, children }));
                }
                *key = u64::from(node);
                #[cfg(test)]
                if self.refuse_after_row {
                    return Err("seeded: refused after the first rebuilt row".into());
                }
            }
            let compared = last.tables.sides.diff_nodes(
                &keys[..batch.len()],
                self.stacking,
                &mut fresh,
                true,
                &mut staged.rows,
                &mut staged.removals,
            );
            core.table_work().count(|c| c.entries_compared += compared);
        }
        // The comparison's order: items in preorder, removals by table, then key.
        staged.items.sort_by_key(|(at, _)| *at);
        helpers::sort_removals(&mut staged.removals);
        Ok(Some(staged))
    }

    /// One node's item and side rows.
    fn row(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        host: HostRow,
        sides: &mut exact_scene::Sides,
    ) -> Result<Item, String> {
        let site_pair = self.site(core, host.row.id).ok_or("missing mounted site")?;
        self.row_with_site(core, host, site_pair, sides)
    }

    fn row_with_site(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        host: HostRow,
        (kind, site): (Kind, Site),
        sides: &mut exact_scene::Sides,
    ) -> Result<Item, String> {
        let kind = if site.node_type == NodeType::Control as u8 {
            Self::kind(&self.plan, site, Some(&host.row), self.hidden_text)
                .map_err(fault)?
                .0
        } else {
            kind
        };
        let finish = |node, children| Ok(Item { node, children });
        let (row, node) = (&host.row, host.node);
        #[cfg(all(exact_native, exact_scene_admission))]
        if kind == Kind::Head {
            if !host.children.is_empty() {
                return Err("a Head holds no children; move them out of the Head".into());
            }
            if let Some(title) = self.native.and_then(|rows| rows.title) {
                title(&row.properties, node, sides)?;
            }
            let head = Node::new(node, host.generation, kind as u32, 0, 0., 0., 0., 0.);
            return finish(head, host.children);
        }
        if SELECT & exact_core_plan::PROPERTY_WORDS != 0 && row.properties.role().is_none() {
            if let Some(tokens) = row
                .properties
                .owned(StringProperty::RoleTokens)
                .map_err(fault)?
            {
                return Err(format!(
                    "role `{tokens}` is not in scene/tables/scene.json; add it there"
                ));
            }
        }
        let [x, y, width, height] = core.host_frame(row);
        let generation = if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            core.list_generation(row.id).unwrap_or(host.generation)
        } else {
            host.generation
        };
        let record = |flags| Node::new(node, generation, kind as u32, flags, x, y, width, height);
        if const { SELECT & exact_core_plan::HIDDEN_TEXT != 0 } && site.hidden {
            return finish(record(exact_scene::flag::AUTHOREDINERT), host.children);
        }
        if cfg!(exact_text_root) {
            let text = row.text.try_string().map_err(fault)?;
            #[cfg(exact_android_canvas)]
            helpers::fixed_label(&host, sides, text);
            #[cfg(not(exact_android_canvas))]
            insert(sides, Text::new(node), text);
            return finish(record(kind.flags()), host.children);
        }
        let extended = core.reader_extended(row.id);
        let carried = (SELECT & exact_core_plan::CARRIED != 0)
            .then(|| row.properties.carried())
            .flatten();
        let carried_ref = carried.as_deref();
        let carried_flag = |id: PropId| {
            use exact_core::scene_delta::columns::Value;
            matches!(
                carried_ref.and_then(|s| s.get(id as u16)),
                Some(Value::Bool(true))
            )
        };
        let paint = (SELECT & exact_core_plan::MOUNTED_STYLE != 0)
            .then(|| core.paint(site.declaration, row, [width, height]))
            .flatten();
        #[cfg(exact_native)]
        {
            let linked = self.native.copied();
            if kind == Kind::Field {
                let mut site = site;
                site.placeholder_colour = paint.as_ref().and_then(|p| p.placeholder);
                let dynamic_type = carried_ref
                    .and_then(|s| crate::carried::column_text(s, PropId::Type))
                    .and_then(|t| t.try_string().ok());
                let control = dynamic_type.as_deref().or_else(|| site.control(&self.plan));
                let margins = extended.map(|e| e.field_margins()).unwrap_or_default();
                crate::native::field(sides, node, margins, site, control, row, linked)?;
                #[cfg(exact_field_decorations)]
                crate::native::decorations::publish(sides, node, &row.properties, self.columns)?;
            }
            if kind == Kind::Box && SELECT & exact_core_plan::STYLE_MASK != 0 {
                helpers::mount_view_reader(core, row.id, node, sides);
            }
            if let Some(tables) = linked {
                if let Some(viewport) = tables.viewport {
                    let root = self.roots.first() == Some(&row.id);
                    viewport(&row.properties, node, root, sides)?;
                }
                if let Some(effect) = tables.effect {
                    let disabled = carried_flag(PropId::DisabledStyled);
                    effect(
                        node,
                        paint.as_ref().and_then(|p| p.opacity),
                        extended.and_then(|e| e.interactive),
                        disabled,
                        sides,
                    );
                }
            }
            let insets = extended.and_then(|e| e.content_insets());
            let ignores = extended.is_some_and(|e| e.ignores_bottom());
            if (ignores || insets.is_some())
                && row
                    .properties
                    .string(StringProperty::NavigationKey)
                    .is_some()
            {
                helpers::route_insets(node, sides, insets.unwrap_or_default(), ignores);
            } else if let Some([top, right, bottom, left]) = insets {
                side(
                    sides,
                    exact_scene::FieldInsets::new(node, top, right, bottom, left),
                );
            }
        }
        let computed_style = (SELECT & exact_core_plan::STYLE_MASK != 0)
            .then(|| core.computed_style(row.id))
            .flatten();
        #[cfg(feature = "development")]
        if !self.unsupported_colours.is_empty() {
            if let Some((_, prop, raw)) = self
                .unsupported_colours
                .iter()
                .find(|(decl, _, _)| *decl == site.declaration)
            {
                return Err(format!(
                    "node {node} has an unsupported colour for {prop} ({raw:?}); add its colour record to the scene"
                ));
            }
        }
        if let Some(style) = computed_style.as_ref() {
            let symbol = cfg!(exact_canvas_images)
                && row
                    .properties
                    .string(StringProperty::ImageSource)
                    .is_some_and(|s| s.starts_with("symbol:"));
            let project = if SELECT & exact_core_plan::BORDERS != 0 {
                crate::border::paint::<true>
            } else {
                crate::border::paint::<false>
            };
            let text_like = matches!(kind, Kind::Text | Kind::Field)
                || (cfg!(exact_native) && kind == Kind::Button);
            let border = extended.map_or_else(Default::default, |e| e.border);
            if let Some(p) = project(
                sides,
                node,
                border,
                style,
                paint.as_ref(),
                text_like,
                symbol,
                cfg!(exact_native) && kind == Kind::Button,
            )? {
                side(sides, p);
            }
        }
        #[cfg(any(exact_apple_world, test))]
        if kind == Kind::Canvas {
            side(sides, exact_scene::Site::new(node, site.declaration));
        }
        #[cfg(exact_native)]
        let presentation = self
            .presentation
            .binary_search_by_key(&site.declaration, |(declaration, _)| *declaration)
            .map(|index| self.presentation[index].1)
            .unwrap_or_default();
        #[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
        if presentation.grouped_edges != 0 {
            let mut record = exact_scene::Site::new(node, site.declaration);
            record.grouped_edges = presentation.grouped_edges;
            side(sides, record);
        }
        #[cfg(exact_geometry_observers)]
        input::observations::project(&self.plan, site.declaration, core, row, node, sides);
        #[cfg(exact_native)]
        crate::native::present::<SELECT>(
            core,
            sides,
            [width, height],
            node,
            kind,
            row,
            computed_style.as_deref(),
            paint.as_ref(),
            presentation,
        )?;
        #[cfg(exact_native)]
        crate::input::input_scroll::placement_row::<SELECT>(sides, node, kind, core, row.id);
        #[cfg(all(exact_native, exact_scene_admission))]
        crate::native::record_colour_scope(sides, node, paint.as_ref());
        #[cfg(exact_canvas_images)]
        let tinted = kind == Kind::Image && paint.as_ref().is_some_and(|p| p.tint.is_some());
        #[cfg(not(exact_canvas_images))]
        let tinted = false;
        #[cfg(exact_native)]
        let has_material = SELECT & exact_core_plan::CARRIED != 0
            && crate::carried::material_row_in(
                node,
                carried_ref,
                computed_style.as_deref(),
                paint.as_ref().and_then(|p| p.glass_tint),
            )
            .is_some_and(|mat| {
                let isolates = mat.material != 0;
                side(sides, mat);
                isolates
            });
        #[cfg(exact_native)]
        if kind == Kind::Button {
            let reader = core.reader();
            let order = reader.child_order(row.id);
            let mut seen_text = false;
            let mut symbol_after_text = None;
            let mut first_text_style = None;
            for i in 0..order.len() {
                let Some(cid) = order.get(i) else { continue };
                let Some((_, csite)) = self.site(core, cid) else {
                    continue;
                };
                let text = csite.node_type == NodeType::Text as u8;
                if !text && csite.node_type != NodeType::Image as u8 {
                    continue;
                }
                let cstyle = (SELECT & exact_core_plan::STYLE_MASK != 0)
                    .then(|| core.computed_style(cid))
                    .flatten();
                if cstyle
                    .as_deref()
                    .is_some_and(|s| s.display == Display::None)
                {
                    continue;
                }
                if !text {
                    symbol_after_text.get_or_insert(seen_text);
                } else if reader
                    .get(cid)
                    .is_some_and(|cn| cn.text.with_str(|t| !t.trim().is_empty()))
                {
                    first_text_style = first_text_style.or(cstyle);
                    seen_text = true;
                }
            }
            if let Some(face) = crate::carried::button_face_row(
                node,
                carried_ref,
                computed_style.as_deref(),
                first_text_style.as_deref(),
                paint.as_ref(),
                symbol_after_text.unwrap_or(false),
            ) {
                side(sides, face);
            }
        }
        #[cfg(not(exact_native))]
        let has_material = carried_ref
            .and_then(|c| crate::carried::column_text(c, PropId::BackgroundMaterial))
            .is_some_and(|s| s.with_str(|w| exact_schema::MATERIALS.contains(&w)));
        if !self.stacking {
            let button = kind == Kind::Button
                && site.node_type == NodeType::Control as u8
                && crate::carried::button_policy_in(carried_ref);
            if let Some((positioned, policy)) = row.paint_position_for(
                tinted || button || has_material || kind == Kind::Canvas,
                SELECT & exact_core_plan::PROPERTY_WORDS != 0,
            ) {
                let rank = i64::from(positioned || policy);
                side(
                    sides,
                    exact_scene::PaintOrder::new(node, rank, 0, policy.into()),
                );
            }
        }
        // An authored direction sets the inline start of text and progress.
        let rtl = matches!(kind, Kind::Text | Kind::Field | Kind::Progress)
            && row.layout.is_some_and(|l| {
                l.text.directed() && l.direction == exact_core_plan::Direction::Rtl
            });
        #[cfg(all(exact_native, target_os = "ios"))]
        let rtl = rtl
            || (presentation.grouped_edges != 0
                && row
                    .layout
                    .is_some_and(|l| l.direction == exact_core_plan::Direction::Rtl));
        let indicators = match extended.map(|e| e.scrollbar_width()) {
            Some(1) => exact_scene::flag::SCROLLBARTHIN,
            Some(2) => exact_scene::flag::SCROLLBARHIDDEN,
            _ => 0,
        };
        let mut listeners = 0;
        let mut drag_start = false;
        if SELECT & exact_core_plan::SCROLL_ACTIONS != 0
            && kind == Kind::Scroll
            && site.declaration != exact_core_plan::lists::VIEW
        {
            let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
            for id in declaration.handlers.iter() {
                match self.plan.handler(id).event {
                    exact_plan::EventKind::Scrolldragstart => drag_start = true,
                    exact_plan::EventKind::Scroll => listeners |= exact_scene::flag::SCROLLCHANGES,
                    exact_plan::EventKind::Scrollend => {
                        listeners |= exact_scene::flag::SCROLLCOMPLETION
                    }
                    _ => {}
                }
            }
        }
        // UIKit can publish a text button without linking the native side tables.
        let text_action = cfg!(exact_native)
            || (cfg!(target_os = "ios") && SELECT & exact_core_plan::PROPERTY_WORDS != 0);
        let activation = if text_action && kind == Kind::Text && site.press {
            exact_scene::flag::PRESSABLE | exact_scene::flag::FOCUSABLE
        } else {
            0
        };
        let flags = kind.flags()
            | activation
            | listeners
            | indicators
            | helpers::header_flags::<SELECT>(&self.plan, site, row)
            | if rtl { exact_scene::flag::LAYOUTRTL } else { 0 }
            | helpers::editor_flags(kind, row);
        #[cfg(exact_native)]
        let flags =
            if presentation.target && row.layout.is_some_and(|layout| layout.pinned_bottom()) {
                flags | exact_scene::flag::HEIGHTDRAGPINNEDBOTTOM
            } else {
                flags
            };
        #[cfg(exact_native)]
        let (mut flags, preview) = crate::submit::native_flags(self, site, row, flags);
        // Android shares bit 6 between field values and image measurement.
        #[cfg(all(exact_native, exact_canvas_images))]
        if exact_core::style_ir::ANDROID_IMAGE_SIZES && kind == Kind::Image {
            use exact_core::layout_seam::LayoutOutput;
            let needs_size = |l: LayoutOutput| l.appearance & LayoutOutput::IMAGE_SIZE != 0;
            if row.layout.is_none_or(needs_size) {
                flags |= exact_scene::flag::FIELDLITERAL;
            }
        }
        #[cfg(exact_native)]
        crate::native::publish_drop(node, &row.properties, sides, preview);
        #[cfg(exact_native)]
        let implicit_role = match row.properties.owned(StringProperty::Href).map_err(fault)? {
            Some(href) if !href.is_empty() => {
                crate::native::publish_drag_offer(node, &row.properties, sides, &self.plan, site)?;
                let external = !href.starts_with('/') || href.starts_with("//");
                if external && !exact_core_plan::valid_href_scheme(&href) {
                    return Err(format!(
                        "href `{href}` needs an absolute app path or URL; write a path starting / or include the URL scheme"
                    ));
                }
                let springload = !external && carried_flag(PropId::Springload);
                let link = exact_scene::Href::new(node, external.into(), springload.into());
                insert(sides, link, href);
                flags |= exact_scene::flag::PRESSABLE | exact_scene::flag::FOCUSABLE;
                Some(exact_scene::Role::Link as u32)
            }
            _ => crate::carried::separator_role(kind, row, core),
        };
        // Carried columns put focus and disabled flags on the node and accessibility state on its row.
        let (flags, mut state) = match (carried_ref.is_some(), self.columns) {
            (true, Some(columns)) => {
                use exact_scene::flag as f;
                let mut flags =
                    (columns.flags)(&row.properties, flags, [f::FOCUSABLE, f::DISABLED]);
                if carried_flag(PropId::Inert) {
                    flags |= f::AUTHOREDINERT;
                }
                if carried_flag(PropId::Autofocus) {
                    flags |= f::AUTOFOCUS;
                }
                #[cfg(exact_canvas_images)]
                if kind == Kind::Image && crate::carried::image_is_lazy(&row.properties) {
                    flags |= f::IMAGELAZY;
                }
                (flags, (columns.state)(&row.properties))
            }
            _ => (flags, (0, 0)),
        };
        #[cfg(exact_native)]
        let flags = if flags & exact_scene::flag::EDITABLE != 0
            || cfg!(exact_mac_focus) && flags & exact_scene::flag::FOCUSABLE != 0
        {
            crate::submit::focus_flags(self, core, row.id, flags)
        } else {
            flags
        };
        #[cfg(all(feature = "painted-range", not(any(exact_native, exact_core_no_std))))]
        if matches!(kind, Kind::Range | Kind::Checkbox | Kind::Switch) {
            use crate::forms::FormState;
            match FormState::read(kind, &row.properties) {
                Some(FormState::Range {
                    value, min, max, ..
                }) => crate::carried::range_position(value, min, max, &mut state),
                Some(FormState::Toggle { checked, .. }) if checked => {
                    state.0 |= exact_scene::state::CHECKED;
                }
                _ => {}
            }
        }
        #[cfg(exact_native)]
        {
            // A listener alone needs a form row even without carried properties.
            let cancel = cfg!(any(not(exact_core_product), exact_file_cancel))
                && kind == Kind::File
                && exact_core_plan::handles(
                    &self.plan,
                    &self.plan.node(exact_plan::NodesId(site.declaration)),
                    exact_plan::EventKind::Cancel,
                );
            let switch_press = cfg!(any(not(exact_core_product), exact_switch_control))
                && kind == Kind::Switch
                && site.press;
            if SELECT & exact_core_plan::CARRIED != 0 || cancel || switch_press {
                if let Some(mut fc) =
                    crate::carried::form_control_row(node, kind, &row.properties, &mut state)
                {
                    fc.flags |= (u32::from(cancel) << 6) | (u32::from(switch_press) << 7);
                    side(sides, fc);
                }
            }
        }
        #[cfg(exact_native)]
        self.publish_refresh(sides, node, kind, site.declaration, &row.properties);
        if row.layout.is_some_and(|l| l.display == Display::None) {
            state.0 |= exact_scene::state::DISPLAYNONE;
        }
        if kind == Kind::Progress && SELECT & exact_core_plan::PROPERTY_WORDS != 0 {
            state.0 &= !exact_scene::state::VALUED;
            state.1 = 0;
            if let Some(scaled) =
                crate::carried::progress_valued_state(&row.properties).map_err(fault)?
            {
                state.0 |= exact_scene::state::VALUED;
                state.1 = scaled;
            }
        }
        #[cfg(exact_native)]
        crate::native::press_feedback(sides, node, flags, paint.as_ref());
        let item = record(flags);
        if site.clips || flags & super::viewport::SCROLL_OWNERS != 0 {
            super::viewport::publish_overflow::<SELECT>(
                core,
                sides,
                &host,
                site.clips,
                drag_start,
                extended,
                &item,
                computed_style.as_deref(),
            )?;
        }
        let fields = crate::carried::display_fields(row, kind).map_err(fault)?;
        #[cfg(exact_canvas_images)]
        if kind == Kind::Image {
            let resolve = if self.portable_symbols {
                (|s| s) as fn(&str) -> &str
            } else {
                exact_schema::apple_symbol_name
            };
            if let Some(image) = row.image(resolve).map_err(fault)? {
                let tint = self.image_paint(
                    core,
                    row,
                    image.kind,
                    image.tint,
                    paint.as_ref().and_then(|p| p.tint),
                );
                if let Some(layout) = row.layout.filter(|_| image.kind == 2) {
                    if layout.text.font() {
                        side(sides, Font::new(node, layout.text.size(layout.font_size)));
                    }
                    let weight = layout.text.scene_weight(false);
                    if weight != 0 {
                        side(
                            sides,
                            TextStyle {
                                node,
                                weight: weight.into(),
                                own_weight: layout.text.own_weight().into(),
                                ..Default::default()
                            },
                        );
                    }
                }
                insert(
                    sides,
                    exact_scene::ImageSource::new(node, image.kind),
                    image.source,
                );
                let fit = paint.as_ref().map_or(0, |p| p.object_fit);
                let (ink, tint) = match tint {
                    Some(exact_core_plan::paint::Tint::Role(id)) if image.kind == 2 => {
                        (u32::from(id), None)
                    }
                    Some(t) => (0, Some(crate::border::image_tint(sides, node, row, t)?)),
                    None => (0, None),
                };
                let extend = crate::carried::image_edges(row).map_err(fault)?;
                let (mode, colors) = paint
                    .as_ref()
                    .map(|p| p.symbol(image.kind))
                    .unwrap_or_default();
                if let Some(s) =
                    exact_scene::ImageStyle::for_image(node, fit, extend, tint, ink, mode, colors)
                {
                    side(sides, s);
                }
            }
        }
        #[cfg(exact_native)]
        if kind == Kind::WebView {
            if let Some(src) = carried_ref.and_then(|c| crate::carried::column_text(c, PropId::Src))
            {
                insert(
                    sides,
                    exact_scene::WebViewSource::new(node),
                    src.try_string().map_err(fault)?,
                );
            }
        }
        #[cfg(exact_native)]
        if kind == Kind::Video {
            let fit = paint.as_ref().map_or(0, |p| p.object_fit);
            crate::carried::publish_media(sides, node, &row.properties, fit).map_err(fault)?;
        }
        #[cfg(exact_native)]
        if let Some(payload) = crate::carried::native_view_payload(kind, &row.properties) {
            insert(sides, exact_scene::NativeViewData::new(node), payload);
        }
        #[cfg(all(exact_native, exact_hatches))]
        if let Some(payload) =
            crate::carried::hatch_payload(kind, &row.properties, &self.plan, self.uikit)
        {
            insert(sides, exact_scene::Hatch::new(node), payload);
        }
        #[cfg(exact_vectors)]
        if matches!(kind, Kind::Svg | Kind::SvgPart) {
            crate::border::project_vector_paint(
                &self.plan,
                sides,
                node,
                kind,
                site,
                row,
                paint.as_ref(),
                core,
                |id| self.site(core, id).map(|(_, s)| s),
            )?;
        }
        #[cfg(exact_native)]
        let fields = {
            let mut fields = fields;
            #[cfg(any(exact_slider_text, exact_dynamic_slider_text))]
            if kind == Kind::Range {
                #[cfg(exact_dynamic_slider_text)]
                let carried_ref = carried_ref.filter(|_| self.slider_text);
                if let Some(text) = carried_ref
                    .and_then(|set| carried::column_text(set, PropId::AccessibilityValueText))
                    .filter(|text| !text.with_str(str::is_empty))
                {
                    fields.text = Some(text.try_string().map_err(fault)?);
                }
            }
            fields.role = fields.role.or(implicit_role);
            fields
        };
        // The image companion replaces the box after roles and hints have been published.
        let (default_role, decorative) = if cfg!(all(exact_advisory, not(exact_canvas_images)))
            && site.node_type == NodeType::Image as u8
        {
            (exact_scene::Role::Image, true)
        } else {
            (kind.role(), kind.decorative_when_unnamed())
        };
        let authored = fields.authored_role(
            default_role as u32,
            decorative,
            exact_scene::Role::None as u32,
        );
        let role = authored.unwrap_or(default_role as u32);
        if authored.is_some() || state.0 != 0 {
            if helpers::custom_radio_group::<SELECT>(role, row) {
                state.0 |= exact_scene::state::CUSTOMRADIOGROUP;
            }
            side(
                sides,
                exact_scene::Authored::new(node, role, state.0, state.1),
            );
        }
        #[cfg(all(exact_native, exact_host_appkit))]
        if self.pointer {
            crate::carried::pointer_target(&self.plan, site, node, sides);
        }
        if let Some(label) = fields.label {
            insert(sides, exact_scene::Label::new(node), label);
        }
        #[cfg(exact_shortcuts)]
        if let Some(keys) = carried::shortcut_prop(&row.properties) {
            insert(sides, exact_scene::Shortcut::new(node), keys);
        }
        #[cfg(exact_advisory)]
        if let Some(hint) = carried::control_hint(kind, role, carried_ref).map_err(fault)? {
            insert(sides, exact_scene::AdvisoryTitle::new(node), hint);
        }
        #[cfg(all(exact_native, exact_host_appkit))]
        if carried_ref.is_some() || self.paste {
            let paste = self.paste
                && site.node_type == NodeType::TextInput as u8
                && exact_core_plan::handles(
                    &self.plan,
                    &self.plan.node(exact_plan::NodesId(site.declaration)),
                    exact_plan::EventKind::Paste,
                );
            crate::carried::keyboard_hints(carried_ref, paste, node, sides).map_err(fault)?;
        }
        #[cfg(exact_native)]
        if let Some(carried) = carried_ref {
            #[cfg(not(exact_advisory))]
            if let Some(help) = crate::carried::column_text(carried, PropId::Title) {
                let help = help.try_string().map_err(fault)?;
                if !help.is_empty() {
                    insert(sides, exact_scene::AdvisoryTitle::new(node), help);
                }
            }
            let [menu_placement, key_shortcuts] =
                [PropId::MenuPlacement, PropId::AccessibilityKeyShortcuts].map(|id| {
                    crate::carried::column_text(carried, id)
                        .and_then(|s| s.try_string().ok())
                        .unwrap_or_default()
                });
            if !menu_placement.is_empty() || !key_shortcuts.is_empty() {
                let title = sides
                    .labels
                    .get(&u64::from(node))
                    .map(|(_, s)| s.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| fields.text.as_deref().filter(|s| !s.is_empty()))
                    .unwrap_or("");
                let disabled = (item.flags & exact_scene::flag::DISABLED) != 0;
                use exact_scene::state::{CHECKED, PRESSED, SELECTED};
                let checked = state.0 & (CHECKED | PRESSED | SELECTED) != 0;
                let flags = u32::from(disabled) | (u32::from(checked) << 1);
                let spec = format!(
                    "{}:{menu_placement}{}:{key_shortcuts}{}:{title}",
                    menu_placement.len(),
                    key_shortcuts.len(),
                    title.len(),
                );
                insert(sides, exact_scene::MenuCommand::new(node, flags), spec);
                if !key_shortcuts.trim().is_empty() {
                    insert(sides, exact_scene::Shortcut::new(node), key_shortcuts);
                }
            }
        }
        if let Some((level, size, weight)) = fields.heading {
            side(sides, exact_scene::Heading::new(node, level, size, weight));
        }
        let is_markdown =
            !cfg!(exact_no_markdown) && kind == Kind::Text && carried::markdown_in(carried_ref);
        if let Some(mut text) = fields.text {
            let record = Text::new(node);
            #[cfg(exact_native)]
            let record = crate::submit::text_record(self, site, record);
            if kind == Kind::Text {
                let transform = computed_style.as_deref().map_or(0, |s| s.text_transform());
                if transform != 0 {
                    text =
                        exact_core::style_ir::apply_text_transform(&text, transform).into_owned();
                }
                #[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
                if is_markdown {
                    let pieces = exact_markdown::pieces(&text);
                    #[cfg(exact_native)]
                    if record.selectable != 0 && transform == 0 {
                        carried::publish_markdown_links(sides, node, &row.properties, &pieces);
                    }
                    #[cfg(exact_markdown_labels)]
                    let displayed = carried::markdown::publish(pieces, core, row.id, node, sides)?;
                    #[cfg(not(exact_markdown_labels))]
                    let displayed = pieces.into_iter().map(|piece| piece.text).collect();
                    text = displayed;
                }
                #[cfg(exact_typography)]
                if let Some(row) = extended {
                    let hyphens = crate::viewport::paragraph_hyphens(row.typography.hyphens);
                    text = hyphens.shown(text.into()).into_owned();
                }
            }
            insert(sides, record, text);
        }
        #[cfg(exact_tier2_text)]
        if kind == Kind::Text {
            if let Some(wire) = core.glyph_lines(row.id) {
                insert(sides, exact_scene::GlyphLines::new(node, 0), wire);
            }
        }
        if let Some(text) = fields.typography {
            // Android draws text on a canvas and needs the size layout measured.
            // Native headings keep their own size, even with an app-defined root.
            let resolved = (cfg!(all(exact_native, target_os = "android")) && kind == Kind::Text)
                || (SELECT & exact_core_plan::ROOT_FONT != 0 && self.root_font);
            let size = text.font.or_else(|| {
                row.layout
                    .filter(|_| resolved && fields.heading.is_none())
                    .map(|layout| layout.text.size(layout.font_size))
            });
            if let Some(font) = size {
                side(sides, Font::new(node, font));
            }
            if let Some([l, d]) = text.color {
                side(sides, TextColour::new(node, l, d));
            }
            if text.weight != 0 || text.alignment != 0 || is_markdown || cfg!(exact_typography) {
                let style = TextStyle {
                    node,
                    alignment: text.alignment,
                    weight: text.weight,
                    own_weight: text.own_weight,
                    ..Default::default()
                };
                #[cfg(exact_typography)]
                let style = {
                    let t = extended.map_or_else(Default::default, |r| r.typography);
                    let ws = exact_schema::WhiteSpace::from_wire(t.whitespace)
                        .ok_or("publish a valid white-space operand")?;
                    TextStyle {
                        direction: text.direction,
                        clamp: t.clamp,
                        hyphens: crate::viewport::paragraph_hyphens(t.hyphens) as u32,
                        trim: t.text_box_trim().into(),
                        edge: t.text_box_edge().into(),
                        overflow: t.overflow.into(),
                        spacing: f32::from_bits(t.spacing),
                        decoration: extended.map_or(0, |r| r.decoration.into()),
                        slant: text.face.slant.into(),
                        numeric: text.face.numeric.into(),
                        family: text.face.family.into(),
                        whitespace: crate::viewport::text_white_space(
                            site.node_type == NodeType::TextInput as u8,
                            is_markdown,
                            ws,
                        ) as u32,
                        baseline: text.baseline,
                        line_height_set: text.has_line_height.into(),
                        line_height: text.line_height,
                        ..style
                    }
                };
                side(sides, style);
            }
        }
        finish(item, host.children)
    }
}

#[path = "publication_helpers.rs"]
mod helpers;
use helpers::fault;
pub(super) use helpers::{is_split_placeholder, navigates, Keyed, Projection, Staged};

#[cfg(test)]
#[path = "publication_tests.rs"]
mod tests;
