//! Navigation keys, back guards, scene extent and native rows that depend on several nodes.
use super::*;

/// The last projection: its tables, each host node's place among their items, and the
/// rows that decide its navigation entries.
#[derive(Clone)]
pub(crate) struct Projection {
    pub rows: exact_core::scene_names::PublishedRows,
    pub tables: Tables,
    pub keyed: Keyed,
    pub stacking_inputs: Option<alloc::rc::Rc<crate::stacking::Retained>>,
    #[cfg(exact_native)]
    pub nav: Option<crate::native::Navigation>,
    #[cfg(exact_native)]
    pub dialogs: crate::native::Dialogs,
}

#[cfg(exact_native)]
impl AsRef<Tables> for Projection {
    fn as_ref(&self) -> &Tables {
        &self.tables
    }
}

#[cfg(exact_native)]
pub(super) fn route_insets(
    node: u32,
    sides: &mut exact_scene::Sides,
    edges: [f32; 4],
    ignores_bottom: bool,
) {
    let (policy, _) = sides
        .controller_margins
        .entry(node.into())
        .or_insert_with(|| (exact_scene::ControllerMargins::new(node, 0), String::new()));
    policy.ignores_bottom = u32::from(ignores_bottom);
    [
        policy.additional_top,
        policy.additional_right,
        policy.additional_bottom,
        policy.additional_left,
    ] = edges;
}

// An unpainted box normally has no UIView. Give a local region reader a
// default margin row, replaced below by any authored margin inputs.
#[cfg(exact_native)]
pub(super) fn mount_view_reader(
    core: &exact_core::CoreSession,
    slot: SlotId,
    node: u32,
    sides: &mut exact_scene::Sides,
) {
    let regions = core.layout_driver().and_then(|d| d.view_regions());
    if regions
        .and_then(|v| v.get(&slot))
        .is_some_and(|r| r.edges != 0)
    {
        side(
            sides,
            exact_scene::ViewMargins::new(node, 0, 0, 0, 0., 0., 0., 0.),
        );
    }
}

impl<const SELECT: u32> Sites<SELECT> {
    #[cfg(exact_native)]
    pub(super) fn publish_controls(
        &self,
        projection: &mut Projection,
        core: &exact_core::CoreSession,
        numbers: &NodeNumbers,
        entries: &routing::Entries,
    ) -> Result<(), String> {
        projection.publish_bars_and_dialogs(
            core,
            numbers,
            &entries.pushed,
            &self.plan,
            self.dialogs,
            self.native.copied(),
        )?;
        if let Some(nav) = &projection.nav {
            self.publish_tab_bars(&core.reader(), numbers, &mut projection.tables, nav.tabbed);
        }
        Ok(())
    }

    pub(crate) fn repeated_site(&self, declaration: u32) -> Option<(Kind, Site)> {
        if const { SELECT & exact_core_plan::WINDOWS != 0 }
            && declaration == exact_core_plan::lists::VIEW
        {
            let view = Site {
                declaration,
                node_type: NodeType::View as u8,
                ..Site::default()
            };
            return Some((Kind::Box, view));
        }
        let declared = exact_plan::NodesId(declaration);
        let read = || {
            #[cfg(test)]
            self.repeated_reads.set(self.repeated_reads.get() + 1);
            Self::kind(
                &self.plan,
                Site::with_styles(&self.plan, declared, None, self.clips),
                None,
                self.hidden_text,
            )
            .ok()
        };
        // Only declaration facts are shared. A control's live role and value
        // still select its kind each time the row is projected.
        #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
        let cache = {
            let enabled = SELECT & exact_core_plan::WINDOWS != 0;
            #[cfg(exact_native)]
            let enabled = enabled || self.scene_wide();
            enabled.then_some(&self.repeated)
        };
        #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
        let cache = self.repeated.as_deref();
        #[cfg(any(
            exact_native,
            exact_host_appkit,
            all(target_os = "linux", not(exact_core_no_std))
        ))]
        if let Some(cache) = cache {
            return *cache.borrow_mut().entry(declaration).or_insert_with(read);
        }
        read()
    }
}

pub(super) fn header_flags<const SELECT: u32>(
    plan: &exact_plan::Plan,
    site: exact_core_plan::Site,
    row: &TextNode,
) -> u32 {
    if SELECT & exact_core_plan::PROPERTY_WORDS != 0
        && row.layout.is_some_and(|layout| layout.sticky_top_edge())
        && site.declaration != exact_core_plan::lists::VIEW
        && exact_core_plan::Site::section_header(plan, exact_plan::NodesId(site.declaration))
    {
        exact_scene::flag::STICKYTOPHEADER
    } else {
        0
    }
}

pub(super) fn custom_radio_group<const SELECT: u32>(role: u32, row: &TextNode) -> bool {
    SELECT & exact_core_plan::PROPERTY_WORDS != 0
        && role == exact_scene::Role::Radiogroup as u32
        && row.layout.is_some_and(|layout| layout.appearance & 3 == 2)
}

pub(super) fn editor_flags(kind: Kind, row: &TextNode) -> u32 {
    #[cfg(all(exact_native, exact_date_input))]
    if kind == Kind::Date && row.properties.flag(PropId::Editable as u16) == Some(false) {
        return exact_scene::flag::FIELDREADONLY;
    }
    if kind != Kind::Field {
        return 0;
    }
    let multiline = row
        .properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|t| t == "textarea");
    // The low two bits hold the computed appearance, including an implied
    // none when an authored background or border resolves to transparent.
    let bare = row.layout.is_some_and(|layout| layout.appearance & 3 == 2);
    (u32::from(multiline) * exact_scene::flag::FIELDMULTILINE)
        | (u32::from(bare) * exact_scene::flag::FIELDBARE)
}

/// The rows a navigation entry is read from: each node with a back action, and each node
/// with a navigation key below one, with its key and outlet, by node and by key. A visit's
/// entry names the first such node in preorder whose key is the visit's, and its outlet.
#[derive(Clone, Default)]
pub(crate) struct Keyed {
    pub backs: alloc::collections::BTreeSet<u32>,
    pub nodes: alloc::collections::BTreeMap<u32, (u64, u32)>,
    pub by_key: alloc::collections::BTreeMap<u64, alloc::collections::BTreeSet<u32>>,
}

impl Keyed {
    /// Whether the node is held as keyed below an outlet or as having a back action.
    pub fn holds(&self, node: u32) -> bool {
        self.nodes.contains_key(&node) || self.backs.contains(&node)
    }
    pub(crate) fn walked_with_key(&mut self, host: &HostRow, key: Option<u64>) {
        if has_back_action(&host.row) {
            self.backs.insert(host.node);
        }
        if let (Some(key), Some(outlet)) = (key, host.outlet) {
            self.put(host.node, Some((key, outlet)));
        }
    }
    /// Make `node` a keyed node below an outlet, or no longer one.
    pub fn put(&mut self, node: u32, keyed: Option<(u64, u32)>) {
        if let Some((key, _)) = self.nodes.remove(&node) {
            let set = self
                .by_key
                .get_mut(&key)
                .expect("a keyed node is listed by key");
            set.remove(&node);
            if set.is_empty() {
                self.by_key.remove(&key);
            }
        }
        if let Some((key, outlet)) = keyed {
            self.nodes.insert(node, (key, outlet));
            self.by_key.entry(key).or_default().insert(node);
        }
    }
}

/// Whether a row carries `navigationSplit="placeholder"` (`LLP 1212.003` D1).
pub(crate) fn is_split_placeholder(row: &exact_core::scene_delta::TextNode) -> bool {
    let id = exact_core_plan::vocab::PropId::NavigationSplit as u16;
    row.properties.carried().is_some_and(|s| {
        matches!(s.get(id), Some(exact_core::scene_delta::columns::Value::Str(t)) if *t == "placeholder")
    })
}

pub(super) fn has_back_action(row: &TextNode) -> bool {
    row.properties
        .string(StringProperty::NavigationBack)
        .is_some()
}

/// Whether a row carries a navigation key, a back action, or a split placeholder.
pub(crate) fn navigates(row: &exact_core::scene_delta::TextNode) -> bool {
    row.properties
        .string(StringProperty::NavigationKey)
        .is_some()
        || has_back_action(row)
        || is_split_placeholder(row)
}

pub(crate) fn fault(e: exact_core::CoreFault) -> String {
    format!("published scene: {e:?}")
}

pub(super) fn sort_removals(removals: &mut [exact_scene::Removal]) {
    // The catalogue assigns table numbers in visitor order.
    removals.sort_unstable_by_key(|r| (r.table, r.key));
}

/// Whether `id` is one of `rows`, the updated rows in ascending slot order.
#[cfg(any(exact_native, exact_tier2_text))]
pub(super) fn is_updated(core: &exact_core::CoreSession, rows: &[TextNode], id: SlotId) -> bool {
    let compare = |row: &TextNode| {
        core.table_work().count(|c| c.entries_compared += 1);
        row.id.cmp(&id)
    };
    rows.binary_search_by(compare).is_ok()
}

impl<const SELECT: u32> Sites<SELECT> {
    pub(crate) fn check_stacking_updates(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: Option<&NodeNumbers>,
        last: &Projection,
        updates: &[TextNode],
    ) -> Option<Vec<(SlotId, crate::stacking::Inputs)>> {
        #[cfg(test)]
        if self.copy_stacking {
            drop(last.stacking_inputs.as_deref().cloned());
        }
        let inputs = (const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking)
            .then_some(last.stacking_inputs.as_deref())
            .flatten();
        let Some(inputs) = inputs else {
            return Some(Vec::new());
        };
        let reader = core.reader();
        let mut changed = Vec::new();
        for row in updates {
            let Some(held) = inputs.get(&row.id) else {
                continue;
            };
            let (kind, site) = self.site(core, row.id)?;
            let next = Self::stacking_inputs(core, row, kind, site);
            if next == *held {
                continue;
            }
            let numbers = numbers.filter(|_| next.own_eq(*held))?;
            for &child in &last.tables.items[last.rows.index(row.id)?].children {
                let id = numbers.id(child)?;
                let (_, s) = self.site(core, id)?;
                if crate::stacking::child_reads_item(core, &reader.get(id)?, s) {
                    return None;
                }
            }
            changed.push((row.id, next));
        }
        Some(changed)
    }

    /// Keep ranks when updated inputs agree, no edited parent held a stacking
    /// descendant and all new inputs are neutral. Retain new dynamic inputs.
    pub(crate) fn structure_keeps_stacking(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        last: &Projection,
        change: &exact_core::scene_delta::PendingChange,
        numbers: &NodeNumbers,
    ) -> Option<Vec<(SlotId, crate::stacking::Inputs)>> {
        if !(const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking) {
            return Some(Vec::new());
        }
        self.check_stacking_updates(core, None, last, &change.updated)?;
        // A positioned descendant can isolate a later sibling of its wrapper.
        // Each such source has a paint row even if its wrapper has none. The old
        // subtree includes any removed or moved child. New children are checked below.
        let ranks = &last.tables.sides.stacking;
        if !ranks.is_empty() {
            for &parent in &change.parents {
                let start = last.rows.index(parent)?;
                let mut end = start;
                while let Some(&node) = last.tables.items[end].children.last() {
                    end = last.rows.index(numbers.id(node)?)?;
                }
                // Items are in preorder. Probe the smaller of this interval and
                // the sparse paint table, without fetching any retained core row.
                let descendants = &last.tables.items[start + 1..end + 1];
                if descendants.len() <= ranks.len() {
                    for item in descendants {
                        core.table_work().count(|c| c.entries_compared += 1);
                        if ranks.contains_key(&u64::from(item.node.node)) {
                            return None;
                        }
                    }
                } else {
                    for &key in ranks.keys() {
                        core.table_work().count(|c| c.entries_compared += 1);
                        let at = last.rows.index(numbers.id(key as u32)?)?;
                        if start < at && at <= end {
                            return None;
                        }
                    }
                }
            }
        }
        let reader = core.reader();
        let mut fresh = Vec::new();
        for &id in &change.created {
            let row = reader.get(id)?;
            let (kind, site) = self.site(core, id)?;
            let inputs = Self::stacking_inputs(core, &row, kind, site);
            if inputs.has_effect() {
                return None;
            }
            if crate::stacking::can_change(&self.plan, site) {
                fresh.push((id, inputs));
            }
        }
        Some(fresh)
    }
}

/// The rows the pending delta rebuilds, held beside the last projection until the revision
/// they make is published.
#[derive(Default)]
pub(crate) struct Staged {
    #[cfg(exact_native)]
    pub(super) dialog_updates: Vec<(u32, crate::native::DialogEntry)>,
    pub(crate) stacking_updates: Vec<(SlotId, crate::stacking::Inputs)>,
    /// The records that changed, in preorder, with their children.
    pub items: Vec<(usize, Item)>,
    pub rows: exact_scene::Sides,
    pub removals: Vec<exact_scene::Removal>,
}

impl Staged {
    /// Install only the changed records, upserts, and removals into `last`.
    pub(crate) fn install(
        self,
        last: &mut Projection,
        rows: exact_scene::Sides,
        removals: &[exact_scene::Removal],
    ) {
        #[cfg(exact_native)]
        for (node, entry) in self.dialog_updates {
            last.dialogs.apply(node, entry);
        }
        for (at, item) in self.items {
            last.tables.items[at].node = item.node;
        }
        for r in removals {
            last.tables.sides.remove(*r);
        }
        last.tables.sides.merge(rows);
    }
}

#[cfg(exact_native)]
impl<const SELECT: u32> Sites<SELECT> {
    pub(crate) fn scene_wide(&self) -> bool {
        self.snap || self.reorder
    }

    /// A leaf has no descendant snap targets. Scroll margins and padding
    /// can change outside the node delta, and a handle can name another row.
    pub(super) fn stage_dependent_rows(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        last: &Projection,
        updates: &[TextNode],
        fresh: &mut exact_scene::Sides,
    ) -> bool {
        if !self.reorder
            && !self.snap_spacing
            && updates.iter().all(|row| {
                last.rows
                    .index(row.id)
                    .is_some_and(|i| last.tables.items[i].children.is_empty())
            })
        {
            let reader = core.reader();
            for row in updates {
                self.snap_row(core, &reader, row, fresh);
            }
            return true;
        }
        self.publish_scene_wide(core, numbers, Some(&last.tables.items), fresh);
        let old = &last.tables.sides;
        core.table_work().count(|c| {
            c.entries_compared +=
                (old.snapports.len() + old.snapareas.len() + old.reorders.len()) as u64
        });
        fresh.snapports == old.snapports
            && fresh.snapareas == old.snapareas
            && fresh.reorders == old.reorders
    }

    pub(super) fn snap_row(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        reader: &exact_core::scene_delta::ReaderProjection,
        row: &TextNode,
        sides: &mut exact_scene::Sides,
    ) {
        let snap = reader.extended(row.id).map_or(0, |e| e.snap);
        if snap != 0 {
            self.publish_snap(core, reader, row, snap, sides);
        }
    }

    /// A snap area depends on every ancestor up to its nearest scroller.
    fn publish_snap(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        reader: &exact_core::scene_delta::ReaderProjection,
        row: &TextNode,
        snap: u8,
        sides: &mut exact_scene::Sides,
    ) {
        let frame = core.host_frame(row);
        let port = || {
            let mut at = row.layout?.parent?;
            let [mut x, mut y, ..] = frame;
            loop {
                let (kind, _) = self.site(core, at)?;
                if kind.flags() & exact_scene::flag::SCROLLS != 0 {
                    let bits = reader.extended(at).map_or(0, |e| e.snap);
                    return Some((reader.number(at)?, bits & 0x0f, [x, y]));
                }
                let parent = reader.get(at)?;
                let [dx, dy, ..] = core.host_frame(&parent);
                x += dx;
                y += dy;
                at = parent.layout?.parent?;
            }
        };
        let owner = (snap >> 4 != 0).then(port).flatten();
        let emit = self
            .native
            .and_then(|t| t.snap)
            .expect("selected snap publisher");
        emit(core, row.id, row.number, snap, frame, owner, sides);
    }

    pub(crate) fn publish_scene_wide(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        items: Option<&[Item]>,
        sides: &mut exact_scene::Sides,
    ) {
        if !self.scene_wide() {
            return;
        }
        let reader = core.reader();
        if self.reorder {
            sides.reorders.clear();
            let site = |id| self.site(core, id);
            crate::reorder::publish_reorder(core, &reader, numbers, site, sides);
        }
        // A full walk already emitted snap rows with each node.
        if let Some(items) = items.filter(|_| self.snap) {
            sides.snapports.clear();
            sides.snapareas.clear();
            for item in items {
                let id = numbers.id(item.node.node).expect("published node");
                let snap = reader.extended(id).map_or(0, |e| e.snap);
                if snap != 0 {
                    let row = reader.get(id).expect("mounted snap node");
                    self.publish_snap(core, &reader, &row, snap, sides);
                }
            }
        }
    }
}

#[cfg(any(test, exact_android_canvas))]
pub(super) fn fixed_label(host: &HostRow, sides: &mut exact_scene::Sides, text: String) {
    if !text.is_empty() {
        insert(sides, Text::new(host.node), text);
    }
    if let Some(layout) = host.row.layout {
        let size = layout.text.size(layout.font_size);
        side(sides, Font::new(host.node, size));
    }
}
