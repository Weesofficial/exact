//! HTML table layout as one CSS Grid (LLP 1153 D7.3), mirroring `kernel/src/style/table.rs`
//! and `kernel/src/layout/table.rs` inside `CoreLayoutDriver`.
use crate::{convert::POSITION, slot_key, CoreLayoutDriver};
use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    vec::Vec,
};
use exact_core::{
    layout_seam::LayoutKind,
    style_ir::{ComputedStyle, Display as CoreDisplay, StylePropId},
    CoreFault, SlotId,
};
use exact_layout::*;
use exact_layout_grid::{
    set_part_sizes, set_table_tracks, TableArea, TableGroup, MAX_TABLE_COLUMNS,
};

/// HTML UA default `border-spacing: 2px`.
const SPACING: f32 = 2.0;
/// HTML UA default padding on `th` and `td`: `1px` on each unsaid side.
const CELL_PADDING: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Table,
    Caption,
    Group,
    Row,
    Cell,
}

impl Part {
    pub(crate) fn of(kind: LayoutKind) -> Option<Self> {
        Some(match kind {
            LayoutKind::Table => Self::Table,
            LayoutKind::TableCaption => Self::Caption,
            LayoutKind::TableHead | LayoutKind::TableBody | LayoutKind::TableFoot => Self::Group,
            LayoutKind::TableRow => Self::Row,
            LayoutKind::TableCell => Self::Cell,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Context {
    Table,
    Block,
    Items,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    table: SlotId,
    area: TableArea,
    spans: (u32, u32),
    /// How many the grid it is in has.
    columns: u32,
    /// Its anonymous table, if the table has them.
    grid: usize,
    /// The anonymous cell around it, if any.
    cell: Option<usize>,
}

#[derive(Clone, Debug, Default)]
struct Anonymous {
    columns: u32,
    /// Whether it is a cell and not a table.
    cell: bool,
    parts: Vec<SlotId>,
    node: Option<NodeKey>,
}

#[derive(Clone, Debug, Default)]
struct Formed {
    columns: u32,
    context: Option<Context>,
    parts: Vec<SlotId>,
    anon: Vec<Anonymous>,
    nested: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tables {
    stale: BTreeSet<SlotId>,
    dirty_parts: BTreeSet<SlotId>,
    dom_children: BTreeMap<SlotId, Vec<SlotId>>,
    formed: BTreeMap<SlotId, Formed>,
    placed: BTreeMap<SlotId, Placed>,
    spans: BTreeMap<SlotId, (Option<u32>, Option<u32>)>,
    /// The boxes without a slot, and where each is placed.
    anon: BTreeMap<NodeKey, LayoutPoint>,
}

impl Tables {
    pub(crate) fn affects(&self, id: SlotId) -> bool {
        self.formed.contains_key(&id) || self.placed.contains_key(&id)
    }
}

pub(crate) fn register_grid_and_table(reg: &mut SolverRegistry) {
    exact_layout_grid::register_measured_grid(reg);
    reg.table = reg.grid;
}

pub(crate) fn register_inline_grid_and_table(reg: &mut SolverRegistry) {
    exact_layout_grid::register_grid(reg);
    reg.table = reg.grid;
}

/// Apply HTML UA `1px` cell padding on any side the author left unsaid (0 in terminal mode).
pub(crate) fn apply_cell_padding(style: &ComputedStyle, terminal: bool, out: &mut BoxStyle) {
    if terminal {
        return;
    }
    const PADS: [StylePropId; 4] = [
        StylePropId::PAD_TOP,
        StylePropId::PAD_RIGHT,
        StylePropId::PAD_BOTTOM,
        StylePropId::PAD_LEFT,
    ];
    for (i, prop) in PADS.into_iter().enumerate() {
        if !style.written(prop) {
            out.padding[i] = LengthValue::Px(CELL_PADDING);
        }
    }
}

impl CoreLayoutDriver {
    pub(crate) fn set_terminal_tables(&mut self) {
        self.terminal_tables = true;
    }

    fn tables_mut(&mut self) -> &mut Tables {
        if self.txn_active && self.tables_before.is_none() {
            self.tables_before = Some(self.tables.clone());
        }
        self.tables
            .get_or_insert_with(|| Box::new(Tables::default()))
    }

    fn spacing(&self) -> [f32; 2] {
        [if self.terminal_tables { 0. } else { SPACING }; 2]
    }

    fn part_of(&self, slot: SlotId) -> Option<Part> {
        let meta = self.nodes.find(&slot_key(slot))?;
        Part::of(meta.kind)
    }

    /// Whether an authored `display` makes a row group, row or cell a box like any other.
    fn is_plain(&self, part: SlotId) -> bool {
        self.nodes
            .find(&slot_key(part))
            .is_some_and(|meta| meta.style.written(StylePropId::DISPLAY))
    }

    fn table_context(&self, slot: SlotId) -> Option<Context> {
        let meta = self.nodes.find(&slot_key(slot))?;
        let own = || {
            if matches!(meta.style.display, CoreDisplay::Flex | CoreDisplay::Grid) {
                Context::Items
            } else {
                Context::Block
            }
        };
        match Part::of(meta.kind)? {
            Part::Table if !meta.style.written(StylePropId::DISPLAY) => Some(Context::Table),
            Part::Table => Some(own()),
            Part::Group | Part::Row => {
                self.part_of(meta.parent?)?;
                let item = self.table_context(meta.parent?) == Some(Context::Items);
                let plain = self.is_plain(slot) && meta.style.display != CoreDisplay::None;
                (item || plain).then(own)
            }
            _ => None,
        }
    }

    fn table_of(&self, slot: SlotId) -> Option<SlotId> {
        if self.table_context(slot).is_some() {
            return None;
        }
        let parent = self.nodes.find(&slot_key(slot))?.parent?;
        match (self.part_of(slot)?, self.part_of(parent)?) {
            (Part::Caption | Part::Group | Part::Row, Part::Table) => {
                (self.table_context(parent) != Some(Context::Items)).then_some(parent)
            }
            (Part::Row, Part::Group) => match self.table_context(parent) {
                Some(Context::Block) => Some(parent),
                Some(Context::Items) => None,
                _ => {
                    let table = self.nodes.find(&slot_key(parent))?.parent?;
                    (self.part_of(table) == Some(Part::Table)).then_some(table)
                }
            },
            (Part::Cell, Part::Row) if self.table_context(parent) == Some(Context::Block) => {
                (!self.is_plain(slot)).then_some(parent)
            }
            (Part::Cell, Part::Row) => self.table_of(parent),
            _ => None,
        }
    }

    fn nearest_table_owner(&self, slot: SlotId) -> Option<SlotId> {
        let mut cur = Some(slot);
        while let Some(s) = cur {
            if self.table_context(s).is_some() {
                return Some(s);
            }
            if let Some(table) = self.table_placing(s) {
                return Some(table);
            }
            cur = self.nodes.find(&slot_key(s)).and_then(|m| m.parent);
        }
        None
    }

    /// Whether `table` is in a flex container, a grid or a cell, with no box out of flow
    /// between them.
    fn is_nested(&self, table: SlotId) -> bool {
        let parent = |slot| {
            let meta = self.nodes.find(&slot_key(slot))?;
            self.nodes.find(&slot_key(meta.parent?))
        };
        core::iter::successors(parent(table), |meta| {
            let out_of_flow = POSITION[usize::from(meta.style.position)] == Position::Absolute;
            self.nodes
                .find(&slot_key(meta.parent.filter(|_| !out_of_flow)?))
        })
        .any(|meta| {
            meta.kind == LayoutKind::TableCell
                || matches!(meta.style.display, CoreDisplay::Flex | CoreDisplay::Grid)
        })
    }

    /// A box's display or position has changed, and with it what is nested in it.
    pub(crate) fn mark_nested_tables(&mut self) {
        let Some(tables) = self.tables.as_deref() else {
            return;
        };
        let formed = tables.formed.iter();
        let changed: Vec<_> = formed
            .filter(|(&table, formed)| formed.nested != self.is_nested(table))
            .map(|(&table, _)| table)
            .collect();
        if !changed.is_empty() {
            self.tables_mut().stale.extend(changed);
        }
    }

    fn mark_table_stale_for(&mut self, slot: SlotId) {
        let owner = self.nearest_table_owner(slot);
        let tables = self.tables.as_deref();
        let placed = self.table_placing(slot);
        let formed = tables.is_some_and(|t| t.formed.contains_key(&slot));
        let stale = [owner, placed, formed.then_some(slot)];
        if stale.iter().any(Option::is_some) {
            self.tables_mut().stale.extend(stale.into_iter().flatten());
        }
    }

    fn tracks_table_children(&self, slot: SlotId) -> bool {
        self.nodes
            .find(&slot_key(slot))
            .is_some_and(|m| tracks_dom_children(m.kind))
    }

    pub(crate) fn table_on_mount(&mut self, id: SlotId, parent: Option<SlotId>, kind: LayoutKind) {
        let tracked = parent.filter(|&p| self.tracks_table_children(p));
        if !kind.is_table_part() && tracked.is_none() {
            return;
        }
        let children = &mut self.tables_mut().dom_children;
        if tracks_dom_children(kind) {
            children.entry(id).or_default();
        }
        if let Some(p) = tracked {
            let list = children.entry(p).or_default();
            if !list.contains(&id) {
                list.push(id);
            }
        }
        self.mark_stale_pair(id, parent);
    }

    fn mark_stale_pair(&mut self, id: SlotId, parent: Option<SlotId>) {
        self.mark_table_stale_for(id);
        if let Some(p) = parent {
            self.mark_table_stale_for(p);
        }
    }

    /// Handle `place_before` when `parent` is a table container whose solver children
    /// are managed by table formation; returns `true` if handled here.
    pub(crate) fn table_place_before(
        &mut self,
        id: SlotId,
        parent: SlotId,
        before: Option<SlotId>,
    ) -> bool {
        if !self.tracks_table_children(parent) {
            return false;
        }
        let list = self.tables_mut().dom_children.entry(parent).or_default();
        list.retain(|&c| c != id);
        let at = before.and_then(|b| list.iter().position(|&c| c == b));
        list.insert(at.unwrap_or(list.len()), id);
        self.mark_table_stale_for(parent);
        true
    }

    pub(crate) fn table_on_style(&mut self, id: SlotId, kind: LayoutKind) {
        if self.tables.is_none() && !kind.is_table_part() {
            return;
        }
        let parent = self.nodes.find(&slot_key(id)).and_then(|m| m.parent);
        let involved = kind.is_table_part()
            || self.tables.as_deref().is_some_and(|t| {
                t.affects(id) || parent.is_some_and(|p| t.formed.contains_key(&p))
            });
        if !involved {
            return;
        }
        self.tables_mut().dirty_parts.insert(id);
        self.mark_stale_pair(id, parent);
    }

    pub(crate) fn table_on_kind(&mut self, id: SlotId, old_kind: LayoutKind, new_kind: LayoutKind) {
        if !old_kind.is_table_part() && !new_kind.is_table_part() {
            return;
        }
        if tracks_dom_children(new_kind) {
            let children: Vec<SlotId> = self
                .key_of(id)
                .map(|k| {
                    self.job
                        .tree()
                        .children(k)
                        .iter()
                        .filter_map(|ck| self.key_to_slot.find(ck).copied())
                        .collect()
                })
                .unwrap_or_default();
            self.tables_mut().dom_children.entry(id).or_insert(children);
        }
        self.tables_mut().dirty_parts.insert(id);
        let parent = self.nodes.find(&slot_key(id)).and_then(|m| m.parent);
        self.mark_stale_pair(id, parent);
    }

    pub(crate) fn table_set_span(&mut self, id: SlotId, row: bool, span: Option<u32>) {
        let entry = self.tables_mut().spans.entry(id).or_default();
        let field = if row { &mut entry.1 } else { &mut entry.0 };
        if *field != span {
            *field = span;
            self.mark_table_stale_for(id);
        }
    }

    pub(crate) fn table_before_unmount(
        &mut self,
        id: SlotId,
        parent: Option<SlotId>,
    ) -> Vec<SlotId> {
        let Some(tables) = self.tables.as_deref() else {
            return Vec::new();
        };
        let parent_tracked = parent.is_some_and(|p| tables.dom_children.contains_key(&p));
        if !parent_tracked
            && !tables.affects(id)
            && !tables.dom_children.contains_key(&id)
            && !tables.spans.contains_key(&id)
            && !tables.stale.contains(&id)
            && !tables.dirty_parts.contains(&id)
        {
            return Vec::new();
        }
        if let Some(p) = parent {
            self.mark_table_stale_for(p);
            if let Some(list) = self.tables_mut().dom_children.get_mut(&p) {
                list.retain(|&c| c != id);
            }
        }
        self.mark_table_stale_for(id);
        let (parts, anon_nodes) = {
            let tables = self.tables_mut();
            tables.stale.remove(&id);
            tables.dirty_parts.remove(&id);
            tables.dom_children.remove(&id);
            tables.placed.remove(&id);
            tables.spans.remove(&id);
            let removed = tables.formed.remove(&id).unwrap_or_default();
            for &part in &removed.parts {
                if tables.placed.get(&part).is_some_and(|p| p.table == id) {
                    tables.placed.remove(&part);
                }
            }
            let mut nodes = Vec::new();
            for node in removed.anon.into_iter().filter_map(|g| g.node) {
                tables.anon.remove(&node);
                nodes.push(node);
            }
            (removed.parts, nodes)
        };
        for anon in anon_nodes {
            if let Some(table_key) = self.key_of(id) {
                let kids = self.job.tree().children(anon).to_vec();
                let mut at = self.job.tree().children(table_key).len();
                for k in kids {
                    self.job.txn_reparent(k, table_key, at);
                    at += 1;
                }
            }
            self.remove_anon_grid(anon);
        }
        parts
    }

    /// Unflatten rows and groups before their parent's solver children become roots.
    pub(super) fn restore_table_parts(
        &mut self,
        parts: impl Iterator<Item = SlotId>,
    ) -> Result<(), CoreFault> {
        for slot in parts {
            if self.table_placing(slot).is_some() {
                continue;
            }
            let Some(key) = self.key_of(slot) else {
                continue;
            };
            // One with a context of its own sees to its children.
            if self.table_context(slot).is_none() {
                let kids = self.slot_keys(self.dom_children_of(slot));
                self.set_solver_children(key, &kids);
            }
            self.restyle_slot(slot)?;
        }
        Ok(())
    }

    fn slot_keys(&self, slots: &[SlotId]) -> Vec<NodeKey> {
        slots.iter().filter_map(|&s| self.flow_key(s)).collect()
    }

    /// The box of `slot`, unless it lies in the top layer and not in its parent.
    fn flow_key(&self, slot: SlotId) -> Option<NodeKey> {
        let meta = self.nodes.find(&slot_key(slot))?;
        meta.key.filter(|_| meta.viewport().is_none())
    }

    fn remove_anon_grid(&mut self, anon: NodeKey) {
        self.job.txn_remove_begin(anon);
        while !self.job.txn_remove_step() {}
    }

    pub(crate) fn table_record_anon_placement(
        &mut self,
        key: NodeKey,
        offset: Option<LayoutPoint>,
    ) -> bool {
        let tables = self.tables.as_deref();
        let owned = tables.is_some_and(|t| t.anon.contains_key(&key));
        if let Some(offset) = offset.filter(|_| owned) {
            self.tables_mut().anon.insert(key, offset);
        }
        owned
    }

    /// The table that places this cell, row or row group, past the boxes between them.
    pub(crate) fn table_placing(&self, slot: SlotId) -> Option<SlotId> {
        Some(self.tables.as_deref()?.placed.get(&slot)?.table)
    }

    /// The nearest box with a slot that `meta` is placed in, and its offset there.
    pub(crate) fn placement_past_tables(
        &self,
        meta: &crate::NodeMeta,
    ) -> (Option<NodeKey>, LayoutPoint) {
        let (mut parent, mut at) = (meta.placed_parent, meta.placed_offset);
        let anon = self.tables.as_deref().map(|t| &t.anon);
        while let Some(offset) = parent.and_then(|key| anon?.get(&key)) {
            at.x = at.x + offset.x;
            at.y = at.y + offset.y;
            parent = parent.and_then(|key| self.job.tree().parent(key));
        }
        (parent, at)
    }

    fn cell_spans(&self, slot: SlotId) -> (u32, u32) {
        let tables = self.tables.as_deref();
        let spans = tables.and_then(|t| t.spans.get(&slot).copied());
        let (col, row) = spans.unwrap_or_default();
        (col.unwrap_or(1), row.unwrap_or(1))
    }

    fn dom_children_of(&self, slot: SlotId) -> &[SlotId] {
        self.tables
            .as_deref()
            .and_then(|t| t.dom_children.get(&slot))
            .map_or(&[], Vec::as_slice)
    }

    fn is_shown(&self, slot: SlotId) -> bool {
        self.nodes
            .find(&slot_key(slot))
            .is_some_and(|m| m.style.display != CoreDisplay::None && !m.is_caption)
    }

    fn form(&self, table: SlotId) -> (Formed, Vec<(SlotId, Placed)>) {
        let context = self.table_context(table);
        let children = self.dom_children_of(table);
        let mut formed = Formed {
            context,
            ..Formed::default()
        };
        let mut placed = Vec::new();
        match context {
            None | Some(Context::Items) => return (formed, placed),
            Some(Context::Table) => return self.form_grid(table, children, context),
            Some(Context::Block) => {}
        }
        let shown: Vec<SlotId> = children
            .iter()
            .copied()
            .filter(|&c| self.is_shown(c))
            .collect();
        // Visible children of another context separate anonymous grids.
        for run in shown
            .split(|&c| self.table_of(c) != Some(table))
            .filter(|run| !run.is_empty())
        {
            let (grid, mut items) = self.form_grid(table, run, context);
            if grid.parts.is_empty() {
                continue;
            }
            let grid_idx = formed.anon.len();
            for item in items.iter_mut().map(|item| &mut item.1) {
                item.grid = grid_idx;
                item.cell = item.cell.map(|at| grid_idx + 1 + at);
            }
            formed.parts.extend(&grid.parts);
            formed.anon.push(Anonymous {
                columns: grid.columns,
                parts: grid.parts,
                ..Default::default()
            });
            formed.anon.extend(grid.anon);
            placed.extend(items);
        }
        (formed, placed)
    }

    fn form_grid(
        &self,
        table: SlotId,
        children: &[SlotId],
        ctx: Option<Context>,
    ) -> (Formed, Vec<(SlotId, Placed)>) {
        let of = |s: SlotId, part: Part| self.part_of(s) == Some(part) && self.is_shown(s);
        let mut out = Vec::new();
        let place = |area, spans| Placed {
            table,
            area,
            spans,
            columns: 0,
            grid: 0,
            cell: None,
        };
        let mut anon = Vec::<Anonymous>::new();
        let whole_item = |slot, row, n| (slot, place(TableArea::whole_rows(row, n), (1, 1)));
        let mut y = 0u32;
        for &c in children.iter().filter(|&&c| of(c, Part::Caption)) {
            out.push(whole_item(c, y, 1));
            y += 1;
        }
        let mut groups: Vec<(Option<SlotId>, Vec<SlotId>)> = Vec::new();
        let (mut head, mut foot) = (None, None);
        let mut run = Vec::new();
        if self.part_of(table) == Some(Part::Table) {
            for &c in children {
                if of(c, Part::Row) || of(c, Part::Group) && self.is_plain(c) {
                    run.push(c);
                    continue;
                }
                if !run.is_empty() {
                    groups.push((None, core::mem::take(&mut run)));
                }
                if of(c, Part::Group) {
                    let rows: Vec<SlotId> = self
                        .dom_children_of(c)
                        .iter()
                        .copied()
                        .filter(|&r| of(r, Part::Row))
                        .collect();
                    let kind = self.nodes.find(&slot_key(c)).map(|m| m.kind);
                    let group = (Some(c), rows);
                    match kind {
                        Some(LayoutKind::TableHead) if head.is_none() => head = Some(group),
                        Some(LayoutKind::TableFoot) if foot.is_none() => foot = Some(group),
                        _ => groups.push(group),
                    }
                }
            }
            if !run.is_empty() {
                groups.push((None, run));
            }
        }
        match self.part_of(table) {
            Some(Part::Group) => groups.push((
                None,
                children
                    .iter()
                    .copied()
                    .filter(|&s| of(s, Part::Row))
                    .collect(),
            )),
            Some(Part::Row) => groups.push((None, alloc::vec![table])),
            _ => {}
        }
        let mut columns = 0u32;
        for (group, rows) in head.into_iter().chain(groups).chain(foot) {
            // Plain boxes next to each other share one anonymous row.
            let plain = |row: &SlotId| *row != table && self.is_plain(*row);
            let rows: Vec<_> = rows.chunk_by(|a, b| plain(a) && plain(b)).collect();
            if let Some(g) = group {
                out.push(whole_item(g, y, rows.len() as u32));
            }
            let mut slots = TableGroup::new(y, rows.len() as u32);
            for boxes in rows {
                slots.start_row();
                let row = boxes[0];
                let cells = if plain(&row) {
                    boxes
                } else if row == table {
                    children
                } else {
                    out.push(whole_item(row, y, 1));
                    self.dom_children_of(row)
                };
                let mut open = None;
                for &cell in cells
                    .iter()
                    .filter(|&&c| self.is_shown(c) && (plain(&row) || of(c, Part::Cell)))
                {
                    // One anonymous cell holds all plain boxes next to each other
                    // (CSS Tables 3 §2.2.1).
                    let plain = self.is_plain(cell);
                    let item = open.filter(|_| plain).unwrap_or_else(|| {
                        let spans = if plain { (1, 1) } else { self.cell_spans(cell) };
                        let mut item = place(slots.cell(spans.0, spans.1), spans);
                        if plain {
                            anon.push(Anonymous {
                                cell: true,
                                ..Default::default()
                            });
                            item.cell = Some(anon.len() - 1);
                        }
                        item
                    });
                    open = plain.then_some(item);
                    if let Some(at) = item.cell {
                        anon[at].parts.push(cell);
                    }
                    columns = columns.max(item.area.column.saturating_add(item.area.columns));
                    out.push((cell, item));
                }
                y += 1;
            }
        }
        let columns = columns.min(MAX_TABLE_COLUMNS);
        for (_, item) in &mut out {
            item.columns = columns;
        }
        let formed = Formed {
            columns,
            context: ctx,
            parts: out.iter().map(|item| item.0).collect(),
            anon,
            ..Default::default()
        };
        (formed, out)
    }

    /// Rebuild all stale table grids before the next layout pass.
    pub(crate) fn refresh_tables(&mut self) -> Result<(), CoreFault> {
        for _ in 0..4 {
            if self.tables.as_deref().is_none_or(|t| t.stale.is_empty()) {
                return Ok(());
            }
            let stale = core::mem::take(&mut self.tables_mut().stale);
            for table in stale {
                self.make_table(table)?;
            }
        }
        Ok(())
    }

    fn set_solver_children(&mut self, parent_key: NodeKey, desired: &[NodeKey]) {
        for (idx, &child_key) in desired.iter().enumerate() {
            let tree = self.job.tree();
            if tree.parent(child_key) != Some(parent_key)
                || tree.child_index(child_key) != Some(idx)
            {
                self.job.txn_reparent(child_key, parent_key, idx);
            }
        }
    }

    fn make_table(&mut self, table: SlotId) -> Result<(), CoreFault> {
        let Some(table_key) = self.key_of(table) else {
            return Ok(());
        };
        let (mut formed, placed) = self.form(table);
        let laid = formed.context == Some(Context::Table);
        let writing = self.job.tree().style(table_key).writing;
        let spacing = self.spacing();
        formed.nested = self.is_nested(table);

        let prior_anon: Vec<NodeKey> = self
            .tables
            .as_deref()
            .and_then(|t| t.formed.get(&table))
            .map(|f| f.anon.iter().filter_map(|g| g.node).collect())
            .unwrap_or_default();
        let tables = self.tables_mut();
        let before = tables.formed.remove(&table).unwrap_or_default();
        let mut was = BTreeMap::new();
        for &slot in &before.parts {
            if tables.placed.get(&slot).is_some_and(|p| p.table == table) {
                was.insert(slot, tables.placed.remove(&slot).unwrap());
            }
        }
        tables.placed.extend(placed.iter().copied());
        for (i, grid) in formed.anon.iter_mut().enumerate() {
            let mut anon_style = BoxStyle {
                writing,
                ..Default::default()
            };
            if grid.cell {
                let first = self.tables_mut().placed[&grid.parts[0]];
                anon_style.display = Display::Block;
                anon_style.part = Some(BoxPart::TableCell);
                anon_style.align_self = AlignSelf::Baseline;
                first.area.place(first.columns, &mut anon_style);
            } else {
                set_table_tracks(grid.columns, spacing, &mut anon_style);
            }
            let node = if let Some(&existing) = prior_anon.get(i) {
                self.job.txn_set_shared_style(existing, Rc::new(anon_style));
                existing
            } else {
                let node = self
                    .job
                    .txn_insert_shared(Some(table_key), Rc::new(anon_style));
                self.tables_mut().anon.insert(node, LayoutPoint::default());
                node
            };
            grid.node = Some(node);
        }
        self.restore_table_parts(before.parts.into_iter())?;

        // The boxes of parts, or the anonymous cells around them.
        let part_keys = |driver: &Self, parts: &[SlotId]| {
            let tables = driver.tables.as_deref().unwrap();
            let around = |slot| formed.anon[tables.placed.get(slot)?.cell?].node;
            let key = |slot| around(slot).or_else(|| driver.flow_key(*slot));
            let mut keys: Vec<_> = parts.iter().filter_map(key).collect();
            keys.dedup();
            keys
        };
        for grid in &formed.anon {
            let items = if grid.cell {
                self.slot_keys(&grid.parts)
            } else {
                part_keys(self, &grid.parts)
            };
            self.set_solver_children(grid.node.unwrap(), &items);
        }
        // The table around a part has set its children and its style.
        let is_part = formed.context.is_none() && self.table_placing(table).is_some();
        // In document order, but for the parts of a table that is laid out as one grid.
        for &owner in core::iter::once(&table).chain(&formed.parts) {
            let own = owner == table;
            if own && is_part || !own && self.table_context(owner).is_some() {
                continue;
            }
            let mut keys = Vec::new();
            if own && laid {
                keys = part_keys(self, &formed.parts);
            }
            let mut last = None;
            for &child in self.dom_children_of(owner) {
                if let Some(p) = self.tables.as_deref().and_then(|t| t.placed.get(&child)) {
                    if own && !laid && p.table == table && last != Some(p.grid) {
                        last = Some(p.grid);
                        keys.extend(formed.anon[p.grid].node);
                    }
                } else {
                    keys.extend(self.flow_key(child));
                }
            }
            if let Some(key) = self.key_of(owner) {
                self.set_solver_children(key, &keys);
            }
        }

        for anon in prior_anon {
            if !formed.anon.iter().any(|g| g.node == Some(anon)) {
                self.tables_mut().anon.remove(&anon);
                self.remove_anon_grid(anon);
            }
        }

        // Restyle child contexts if formatting context changed.
        let child_contexts: Vec<SlotId> = self
            .dom_children_of(table)
            .iter()
            .copied()
            .filter(|&c| {
                let ctx = self.table_context(c);
                let prev = self.tables.as_deref().and_then(|t| t.formed.get(&c));
                (ctx.is_some() || prev.is_some())
                    && (before.context != formed.context || prev.is_none_or(|f| f.context != ctx))
            })
            .collect();
        if !child_contexts.is_empty() {
            self.tables_mut().stale.extend(child_contexts);
        }

        if formed.context.is_some() {
            self.tables_mut().formed.insert(table, formed);
        }
        if !is_part {
            self.restyle_slot(table)?;
        }
        for (slot, placement) in placed {
            if self.tables_mut().dirty_parts.remove(&slot) || was.get(&slot) != Some(&placement) {
                self.restyle_slot(slot)?;
            }
        }
        Ok(())
    }

    /// A change of environment or visibility can restyle a box without reforming its grid.
    pub(super) fn apply_table_style(
        &self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
        out: &mut BoxStyle,
    ) {
        if out.display == Display::None {
            return;
        }
        let tables = self.tables.as_deref().unwrap();
        if let Some(grid) = tables
            .formed
            .get(&id)
            .filter(|g| g.context == Some(Context::Table))
        {
            set_table_tracks(grid.columns, self.spacing(), out);
            out.part = grid.nested.then_some(BoxPart::NestedTable);
            if !style.written(StylePropId::BOX_SIZING) {
                out.box_sizing = BoxSizing::BorderBox;
            }
            return;
        }
        let Some(p) = tables.placed.get(&id).filter(|p| p.cell.is_none()) else {
            return;
        };
        let Some(part) = Part::of(kind) else { return };
        match part {
            Part::Caption => out.part = Some(BoxPart::TableCaption),
            Part::Group | Part::Row | Part::Cell => {
                let part = match kind {
                    LayoutKind::TableRow => BoxPart::TableRow,
                    LayoutKind::TableHead => BoxPart::TableHead,
                    LayoutKind::TableFoot => BoxPart::TableFoot,
                    LayoutKind::TableCell => BoxPart::TableCell,
                    _ => BoxPart::TableBody,
                };
                out.margin = [LengthValue::Px(0.); 4];
                set_part_sizes(part, self.job.tree().calc_table(), out);
                if part != BoxPart::TableCell {
                    out.padding = [LengthValue::Px(0.); 4];
                    out.border = LayoutSides::default();
                    out.overflow = [Overflow::Visible; 2];
                } else if out.display == Display::Block {
                    out.align_content = AlignContent::Center;
                }
            }
            Part::Table => return,
        }
        p.area.place(p.columns, out);
    }
}

fn tracks_dom_children(kind: LayoutKind) -> bool {
    matches!(Part::of(kind), Some(Part::Table | Part::Group | Part::Row))
}
