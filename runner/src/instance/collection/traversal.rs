//! Generic tree consumers visit only mounted authored rows, never private wrappers.
use super::*;
impl Collection {
    pub(in crate::instance) fn add_children<'a>(&'a self, stack: &mut Vec<&'a Child>) {
        // Only rows whose plan can hold an inner list: nothing else in a row
        // is a collection (LLP 1070 N6, one level down).
        let Some(inner) = &self.inner else { return };
        for row in &self.mounted {
            stack.extend(row.row.roots.iter().filter(|c| inner.may_hold(c)));
        }
    }
    /// [`Self::add_children`] for a walk that changes the rows' lists.
    pub(in crate::instance) fn add_children_mut<'a>(&'a mut self, stack: &mut Vec<&'a mut Child>) {
        let Some(inner) = &self.inner else { return };
        for row in &mut self.mounted {
            stack.extend(row.row.roots.iter_mut().filter(|c| inner.may_hold(c)));
        }
    }
    /// How many rows the list has, mounted or not.
    pub(in crate::instance) fn logical_len(&self) -> usize {
        self.index.len()
    }
    /// A row's position by its identity (a wrapper's `listItemKey`).
    pub(in crate::instance) fn logical_index(&self, key: &str) -> Option<usize> {
        self.index.position(key)
    }
    /// The mounted rows by position.
    pub(in crate::instance) fn mounted_rows(&self) -> impl Iterator<Item = (usize, &Row)> {
        self.mounted.iter().map(|m| (m.position, &m.row))
    }
    /// Row `position`, realized for reading only.
    pub(in crate::instance) fn logical_row(
        &self,
        u: &mut Update<'_>,
        position: usize,
        frames: &[Frame],
    ) -> Result<Row, InstanceError> {
        self.finish(self.create_row(u, position, frames))
    }
    /// Whether `view` belongs to a mounted row.
    pub(in crate::instance) fn contains(&self, view: ViewId) -> bool {
        self.mounted
            .iter()
            .any(|m| crate::instance::find::contains(&m.row.roots, view))
    }
    /// The mounted row a wrapper view holds.
    pub(in crate::instance) fn row_by_wrapper(&self, wrapper: ViewId) -> Option<&Row> {
        self.mounted
            .iter()
            .find(|m| m.wrapper == wrapper)
            .map(|m| &m.row)
    }
    pub(in crate::instance) fn site(
        &self,
        view: ViewId,
        path: &mut Vec<InstanceStep>,
    ) -> Option<(NodesId, u32)> {
        for row in &self.mounted {
            path.push(InstanceStep::Row {
                region: self.region,
                key: row.row.key.clone(),
            });
            for child in &row.row.roots {
                let found = match child {
                    Child::Node(n) => n.site(view, path),
                    Child::Region(r) => r.site(view, path),
                };
                if found.is_some() {
                    return found;
                }
            }
            path.pop();
        }
        None
    }
}
impl Tree {
    /// The event's physical offset, not a pending correction's destination.
    pub(crate) fn collection_scroll_anchor(
        &self,
        kernel: &exact_kernel::Kernel,
        view: ViewId,
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    ) -> Option<(Value, f64)> {
        if !self.has_collections {
            return None;
        }
        let c = find_collection(&self.children, view)?;
        let (at, port) = match c.axis {
            ListAxis::Vertical => (top, height),
            ListAxis::Horizontal => (left, width),
        };
        // Native scroll coordinates include the border; browser scroll offsets
        // already exclude it and have no kernel layout insets.
        let origin = kernel
            .node(view)
            .and_then(|node| {
                let (left, top, _, _) = kernel.resolved_padding(node.key)?;
                let (border_left, border_top, _, _) = kernel.resolved_border(node.key)?;
                Some(match c.axis {
                    ListAxis::Vertical => f64::from(top + border_top),
                    ListAxis::Horizontal => f64::from(left + border_left),
                })
            })
            .unwrap_or_else(|| c.index.leading());
        let offset = (at - origin).max(-c.index.leading());
        // The first row shown in the port, and how far into it the port
        // starts as shown. A host that draws edges on device pixels puts its
        // scroll offsets on them too (iOS's `PixelGrid`; a browser:
        // Chromium's `PixelSnappedIntRect`), each edge taken to a layout
        // unit (1/64) and rounded to the nearest pixel with a half up, so a
        // jump to a row whose start is off the grid lands up to half a
        // device pixel from it: a row ending less than half a device pixel
        // past the port's start is drawn wholly before it, and a row
        // starting within half a device pixel of it is drawn at it. Where a
        // host draws fractional edges, that row is a fainter line than one
        // pixel's, and is not counted either.
        let half = 0.5 / f64::from(kernel.display_scale());
        let unit = |v: f64| (v * 64.0).round() / 64.0;
        let mut position = c.index.row_at(offset.max(c.index.fixed_size(0))).ok()??;
        // Past each row drawn before the port: `row_at` passes rows of no
        // height, and this, rows too short to reach it.
        while let Some(end) = c.index.prefix(position + 1) {
            match c.index.row_at(end).ok().flatten() {
                Some(next) if next > position && unit(end) - offset < half => position = next,
                _ => break,
            }
        }
        let start = c.index.prefix(position)?;
        if port <= 0.0 || start >= offset + port {
            return None;
        }
        let within = offset - start;
        let drawn = offset - unit(start);
        Some((
            Value::str(&super::super::key_text(c.keys.get(position)?)?[2..]),
            if drawn > -half && drawn <= half {
                0.0
            } else {
                within
            },
        ))
    }
    /// O(live instances) snapshots. No unmounted record/key serialization.
    pub fn collections(&self) -> Vec<CollectionSnapshot> {
        self.collections_with(usize::MAX)
    }
    /// [`Tree::collections`] with only each list's first mounted row: what a
    /// host's per-step scheduling and port geometry read, without a row
    /// record per mounted row.
    pub fn collections_shallow(&self) -> Vec<CollectionSnapshot> {
        self.collections_with(1)
    }
    /// One list's snapshot ([`Tree::collections`]'s entry for `view`).
    pub fn collection(&self, view: ViewId) -> Option<CollectionSnapshot> {
        if !self.has_collections {
            return None;
        }
        find_collection(&self.children, view).map(Collection::snapshot)
    }
    /// Whether list `view` has shown its settled first rows ([`Collection::live`]).
    pub fn collection_live(&self, view: ViewId) -> bool {
        self.has_collections && find_collection(&self.children, view).is_some_and(|c| c.live())
    }
    /// `view`'s mounted rows as (wrapper, epoch) into `out` (cleared first):
    /// which rows are mounted and bound to what, without their geometry.
    pub fn collection_mounted(&self, view: ViewId, out: &mut Vec<(ViewId, u64)>) {
        out.clear();
        if !self.has_collections {
            return;
        }
        if let Some(collection) = find_collection(&self.children, view) {
            out.extend(collection.mounted.iter().map(|r| (r.wrapper, r.epoch)));
        }
    }
    /// Each mounted list's view, data generation and whether it runs along
    /// x, with no snapshot: what a host compares between layouts to know
    /// whose rows its data moved.
    pub fn collection_data(&self) -> Vec<(ViewId, u64, bool)> {
        if !self.has_collections {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut stack: Vec<_> = self.children.iter().collect();
        while let Some(child) = stack.pop() {
            match child {
                Child::Node(node) => {
                    if let Some(collection) = node.collection() {
                        out.push((
                            collection.view,
                            collection.data_generation,
                            collection.axis == super::ListAxis::Horizontal,
                        ));
                        collection.add_children(&mut stack);
                    }
                    if node.contains_collections {
                        stack.extend(node.children.iter());
                    }
                }
                Child::Region(region) if region.contains_collections => match &region.active {
                    Active::Arm { roots, .. } => stack.extend(roots.iter()),
                    Active::Rows { rows } => {
                        for row in rows {
                            stack.extend(row.roots.iter());
                        }
                    }
                },
                Child::Region(_) => {}
            }
        }
        out
    }
    fn collections_with(&self, rows: usize) -> Vec<CollectionSnapshot> {
        if !self.has_collections {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut stack: Vec<_> = self.children.iter().collect();
        while let Some(child) = stack.pop() {
            match child {
                Child::Node(node) => {
                    if let Some(collection) = node.collection() {
                        out.push(collection.snapshot_rows(rows));
                        collection.add_children(&mut stack);
                    }
                    if node.contains_collections {
                        stack.extend(node.children.iter());
                    }
                }
                Child::Region(region) if region.contains_collections => match &region.active {
                    Active::Arm { roots, .. } => stack.extend(roots.iter()),
                    Active::Rows { rows } => {
                        for row in rows {
                            stack.extend(row.roots.iter());
                        }
                    }
                },
                Child::Region(_) => {}
            }
        }
        out.sort_by_key(|c| c.view);
        out
    }
    /// Checked host projection: traversal storage is bounded before reservation;
    /// count every row/collection before allocating any owned snapshot or row.
    pub fn collections_bounded(
        &self,
        max_collections: usize,
        max_rows: usize,
        max_traversal: usize,
        max_json_bytes: usize,
    ) -> Result<Vec<CollectionSnapshot>, &'static str> {
        if !self.has_collections {
            return Ok(Vec::new());
        }
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(max_traversal)
            .map_err(|_| "collection stack allocation")?;
        let mut roots = Vec::new();
        roots
            .try_reserve_exact(max_traversal)
            .map_err(|_| "collection root stack allocation")?;
        let mut counts = (0usize, 0usize, 0usize);
        // First pass is borrowed only, including each wrapper's first authored root.
        self.visit_collections_bounded(&mut stack, max_traversal, |c| {
            counts.0 = counts.0.checked_add(1).ok_or("collection count overflow")?;
            counts.1 = counts
                .1
                .checked_add(c.mounted.len())
                .ok_or("collection row overflow")?;
            if counts.0 > max_collections || counts.1 > max_rows {
                return Err("collection projection capacity");
            }
            if let Some(fixed) = &c.fixed {
                for roots in &fixed.roots {
                    counts.2 = counts
                        .2
                        .checked_add(roots.len())
                        .ok_or("collection fixed roots overflow")?;
                }
            }
            for row in &c.mounted {
                first_root_bounded(&row.row.roots, &mut roots, max_traversal)?;
            }
            Ok(())
        })?;
        // JSON has no source strings. 1024 per row includes two worst-case
        // finite f64 decimal spellings, integer identities, names and punctuation;
        // 1024 per collection includes fixed metadata, extent, correction and travel bounds.
        // Each fixed root adds a u32 and its separator (at most 12 bytes).
        // No snapshot clone precedes this conservative wire admission.
        let wire = counts
            .0
            .checked_add(counts.1)
            .and_then(|n| n.checked_mul(1024))
            .and_then(|n| {
                counts
                    .2
                    .checked_mul(12)
                    .and_then(|roots| n.checked_add(roots))
            })
            .and_then(|n| n.checked_add(2))
            .ok_or("collection wire overflow")?;
        if wire > max_json_bytes {
            return Err("collection wire capacity");
        }
        let mut out = Vec::new();
        out.try_reserve_exact(counts.0)
            .map_err(|_| "collection snapshot allocation")?;
        self.visit_collections_bounded(&mut stack, max_traversal, |c| {
            let mut rows = Vec::new();
            rows.try_reserve_exact(c.mounted.len())
                .map_err(|_| "collection rows allocation")?;
            for row in &c.mounted {
                rows.push(CollectionRow {
                    view: row.wrapper,
                    root: first_root_bounded(&row.row.roots, &mut roots, max_traversal)?,
                    index: row.position,
                    start: c.index.prefix(row.position).unwrap(),
                    size: (c.index.height(row.position).unwrap() - c.index.item_gap()).max(0.0),
                    epoch: row.epoch,
                    measured: c.index.is_measured_at(row.position),
                });
            }
            out.push(CollectionSnapshot {
                view: c.view,
                axis: c.axis,
                parent: c.parent,
                restored: c.restored,
                live: c.live,
                at_end: c.at_end,
                seeking: c.target.is_some() && !c.request_waits(),
                waiting: c.request_waits(),
                request: c.request,
                revision: c.revision,
                scroll_sequence: c.geometry.as_ref().map_or(0, |g| g.scroll_sequence),
                count: c.index.len(),
                fixed: c.fixed_snapshot(),
                total_extent: c.index.total_height(),
                rows,
                correction: c.correction,
                pending: c.asks_report(),
                window: c.built_window(),
            });
            Ok(())
        })?;
        out.sort_unstable_by_key(|c| c.view);
        Ok(out)
    }
    fn visit_collections_bounded<'a>(
        &'a self,
        stack: &mut Vec<&'a Child>,
        limit: usize,
        mut visit: impl FnMut(&'a Collection) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        stack.clear();
        push_children_bounded(stack, &self.children, limit)?;
        let mut visited = 0usize;
        while let Some(child) = stack.pop() {
            visited = visited
                .checked_add(1)
                .ok_or("collection traversal overflow")?;
            if visited > limit {
                return Err("collection traversal capacity");
            }
            match child {
                Child::Node(n) => {
                    if let Some(c) = n.collection() {
                        visit(c)?;
                        for row in &c.mounted {
                            push_children_bounded(stack, &row.row.roots, limit)?;
                        }
                    }
                    push_children_bounded(stack, &n.children, limit)?;
                }
                Child::Region(r) => push_active_bounded(stack, &r.active, limit)?,
            }
        }
        Ok(())
    }
    /// Consume a host's latest quiet offset without evaluating or publishing.
    pub(crate) fn collection_travel(
        &mut self,
        view: ViewId,
        revision: u64,
        sequence: u64,
        offset: f64,
    ) {
        if !offset.is_finite() || offset.abs() > f64::from(f32::MAX) {
            return;
        }
        let Some(c) = find_collection_mut(&mut self.children, view) else {
            return;
        };
        if revision < c.offset_revision || revision > c.revision {
            return;
        }
        if revision < c.revision && c.correction.is_some() {
            return;
        }
        if let Some(g) = c
            .geometry
            .as_mut()
            .filter(|g| sequence >= g.scroll_sequence)
        {
            g.offset = offset;
            g.scroll_sequence = sequence;
            if revision == c.revision {
                // Main applied this snapshot's correction before noting travel.
                c.correction = None;
            }
        }
    }

    /// Targeted geometry update. Never evaluates collection data or key expressions,
    /// settles resources, or traverses unmounted rows. An edge is returned only
    /// for accepted geometry; the runner dispatches it after committing the ops.
    pub(crate) fn update_collection(
        &mut self,
        u: &mut Update<'_>,
        mut feedback: CollectionFeedback,
        fill: CollectionFill,
    ) -> Result<(bool, Option<CollectionEdges>), InstanceError> {
        if !self.has_collections {
            self.last_work = u.work;
            return Ok((false, None));
        }
        let Some(target) = find_collection_mut(&mut self.children, feedback.view) else {
            self.last_work = u.work;
            return Ok((false, None));
        };
        // A queued build uses travel consumed before its owner job. Immediate
        // reports still reject an older sequence: only main may retire rows.
        if fill.create_only && feedback.revision == target.revision {
            if let Some(g) = target
                .geometry
                .as_ref()
                .filter(|g| g.scroll_sequence > feedback.scroll_sequence)
            {
                feedback.offset = g.offset;
                feedback.scroll_sequence = g.scroll_sequence;
            }
        }
        let Some(by_view) = target.finish(target.prepare_feedback(&feedback, fill))? else {
            self.last_work = u.work;
            return Ok((false, None));
        };
        let categories = [
            feedback.focus_view.is_some(),
            feedback.interaction_view.is_some(),
        ];
        let transfers = categories.into_iter().any(|transfer| transfer);
        let (target, released) = if transfers {
            let released =
                release_other_pins(&mut self.children, u, &[], feedback.view, categories)?;
            (
                find_collection_mut(&mut self.children, feedback.view),
                released,
            )
        } else {
            (Some(target), false)
        };
        if let Some(target) = target {
            if let Some(edge) =
                target.operate(|c| c.feedback_within(u, &feedback, &by_view, fill))?
            {
                if transfers {
                    u.detach_before_destroy();
                }
                self.last_work = u.work;
                return Ok((released, edge));
            }
        }
        #[cfg(test)]
        {
            self.collection_walks += 1;
        }
        let (changed, edge) = feedback_walk(&mut self.children, u, &[], &feedback, &by_view, fill)?
            .unwrap_or((false, None));
        u.detach_before_destroy();
        self.last_work = u.work;
        Ok((changed || released, edge))
    }
    /// [`Collection::reveal_at`] for list `view`.
    pub(crate) fn show_collection(&mut self, u: &mut Update<'_>, view: ViewId, offset: f64) {
        if let Some(collection) = find_collection_mut(&mut self.children, view) {
            collection.reveal_at(u, offset);
        }
    }
    pub(crate) fn has_collection(&self, view: ViewId) -> bool {
        find_collection(&self.children, view).is_some()
    }
    /// Publish one fresh set of host measurement identities after a deferred
    /// edge's state change settles. No keys, data or row bodies are evaluated.
    /// Reuses the hosts' bounded feedback scheduling, even for unchanged rows.
    pub(crate) fn wake_collection_edge(&mut self, view: ViewId) -> Result<(), InstanceError> {
        if let Some(collection) = find_collection_mut(&mut self.children, view) {
            collection.operate(|c| {
                for row in &mut c.mounted {
                    row.epoch = advance(&mut c.next_epoch)?;
                }
                c.bump_revision()
            })?;
        }
        Ok(())
    }
    /// A refused action did not consume its edge. Retry only on later accepted
    /// host feedback, never by redispatching inside the current call.
    pub(crate) fn rearm_collection_edge(&mut self, view: ViewId, event: EventKind) {
        if let Some(collection) = find_collection_mut(&mut self.children, view) {
            let index = match event {
                EventKind::Reachstart => 0,
                EventKind::Reachend => 1,
                _ => unreachable!("collection edge"),
            };
            collection.edge_armed[index] = true;
            // Nothing was asked: an unanswered `reachstart` is not left
            // behind to take an edit for its page.
            if index == 0 {
                collection.start_asked = false;
            }
        }
    }
    /// Consume the second candidate after the runner established a pure no-op.
    pub(crate) fn take_collection_end(&mut self, view: ViewId) -> bool {
        let Some(collection) = find_collection_mut(&mut self.children, view) else {
            return false;
        };
        if !collection.edge_armed[1] {
            return false;
        }
        collection.disarm_edge(1);
        true
    }
}
fn feedback_walk(
    children: &mut [Child],
    u: &mut Update<'_>,
    frames: &[Frame],
    feedback: &CollectionFeedback,
    by_view: &BTreeMap<ViewId, usize>,
    fill: CollectionFill,
) -> Result<Option<(bool, Option<CollectionEdges>)>, InstanceError> {
    for child in children {
        let found = match child {
            Child::Node(node) => {
                if let Some(collection) = super::state::list_mut(&mut node.rare) {
                    if collection.view == feedback.view {
                        return collection
                            .operate(|c| c.feedback(u, frames, feedback.clone(), by_view, fill))
                            .map(Some);
                    }
                    // An inner list is only where the plan can put one.
                    if let Some(sites) = collection.inner.clone() {
                        for row in &mut collection.mounted {
                            if !row.row.roots.iter().any(|c| sites.may_hold(c)) {
                                continue;
                            }
                            let mut inner = frames.to_vec();
                            inner.push(row.row.frame.clone());
                            if let Some(result) = feedback_walk(
                                &mut row.row.roots,
                                u,
                                &inner,
                                feedback,
                                by_view,
                                fill,
                            )? {
                                return Ok(Some(result));
                            }
                        }
                    }
                }
                if node.contains_collections {
                    feedback_walk(&mut node.children, u, frames, feedback, by_view, fill)?
                } else {
                    None
                }
            }
            Child::Region(region) if region.contains_collections => match &mut region.active {
                Active::Arm { roots, frame, .. } => {
                    let mut inner = frames.to_vec();
                    inner.push(frame.scope());
                    feedback_walk(roots, u, &inner, feedback, by_view, fill)?
                }
                Active::Rows { rows } => {
                    for row in rows {
                        let mut inner = frames.to_vec();
                        inner.push(row.frame.clone());
                        if let Some(result) =
                            feedback_walk(&mut row.roots, u, &inner, feedback, by_view, fill)?
                        {
                            return Ok(Some(result));
                        }
                    }
                    None
                }
            },
            Child::Region(_) => None,
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

fn find_collection(children: &[Child], view: ViewId) -> Option<&Collection> {
    let mut stack: Vec<_> = children.iter().collect();
    while let Some(child) = stack.pop() {
        match child {
            Child::Node(node) => {
                if let Some(collection) = node.collection() {
                    if collection.view == view {
                        return Some(collection);
                    }
                    collection.add_children(&mut stack);
                }
                if node.contains_collections {
                    stack.extend(node.children.iter());
                }
            }
            Child::Region(region) if region.contains_collections => match &region.active {
                Active::Arm { roots, .. } => stack.extend(roots.iter()),
                Active::Rows { rows } => {
                    for row in rows {
                        stack.extend(row.roots.iter());
                    }
                }
            },
            Child::Region(_) => {}
        }
    }
    None
}

fn find_collection_mut(children: &mut [Child], view: ViewId) -> Option<&mut Collection> {
    let mut stack: Vec<_> = children.iter_mut().collect();
    while let Some(child) = stack.pop() {
        match child {
            Child::Node(node) => {
                if node.collection().is_some_and(|c| c.view == view) {
                    return node.collection_mut();
                }
                // A nested collection lives in a mounted row (LLP 1070 N1).
                if let Some(collection) = super::state::list_mut(&mut node.rare) {
                    collection.add_children_mut(&mut stack);
                }
                if node.contains_collections {
                    stack.extend(node.children.iter_mut());
                }
            }
            Child::Region(region) if region.contains_collections => match &mut region.active {
                Active::Arm { roots, .. } => stack.extend(roots.iter_mut()),
                Active::Rows { rows } => {
                    for row in rows {
                        stack.extend(row.roots.iter_mut());
                    }
                }
            },
            Child::Region(_) => {}
        }
    }
    None
}

fn release_other_pins(
    children: &mut [Child],
    u: &mut Update<'_>,
    frames: &[Frame],
    target: ViewId,
    categories: [bool; 2],
) -> Result<bool, InstanceError> {
    let mut changed = false;
    for child in children {
        match child {
            Child::Node(node) => {
                if let Some(collection) = super::state::list_mut(&mut node.rare) {
                    // The addressed list's ancestors keep their rows: the new
                    // pin's chain runs through them (LLP 1070 N5), and
                    // releasing one would retire the row that holds it.
                    if collection.view != target && !collection.contains(target) {
                        changed |= collection.operate(|c| c.release_pins(u, frames, categories))?;
                    }
                    for row in &mut collection.mounted {
                        let mut inner = frames.to_vec();
                        inner.push(row.row.frame.clone());
                        changed |=
                            release_other_pins(&mut row.row.roots, u, &inner, target, categories)?;
                    }
                }
                if node.contains_collections {
                    changed |=
                        release_other_pins(&mut node.children, u, frames, target, categories)?;
                }
            }
            Child::Region(region) if region.contains_collections => match &mut region.active {
                Active::Arm { roots, frame, .. } => {
                    let mut inner = frames.to_vec();
                    inner.push(frame.scope());
                    changed |= release_other_pins(roots, u, &inner, target, categories)?;
                }
                Active::Rows { rows } => {
                    for row in rows {
                        let mut inner = frames.to_vec();
                        inner.push(row.frame.clone());
                        changed |=
                            release_other_pins(&mut row.roots, u, &inner, target, categories)?;
                    }
                }
            },
            Child::Region(_) => {}
        }
    }
    Ok(changed)
}

/// Check the template, including inactive arms and rows not yet materialized:
/// a row may hold a virtualized list with a constant `virtualized=true`, one
/// level down (LLP 1070 N6); a dynamic opt-in, at any depth, could become
/// enabled later and is refused, as is a list inside the inner one. An
/// explicit false stays an ordinary eager list. Whether the rows can hold one.
pub(super) fn validate_nesting(
    plan: &Plan,
    sites: &SiteIndex,
    region: RegionsId,
) -> Result<Option<Rc<InnerSites>>, InstanceError> {
    let constant = |value: u8| {
        [
            exact_plan::Opcode::Bool as u8,
            value,
            exact_plan::Opcode::Return as u8,
        ]
    };
    let mut nested = false;
    // Every site visited, with the one above it, so an inner list's path up
    // to the row's root can be marked (`InnerSites`).
    let mut visited: Vec<(Site, Option<usize>)> = Vec::new();
    let mut lists: Vec<usize> = Vec::new();
    let mut stack: Vec<_> = sites
        .children(None, plan.region(region).arms.iter().next())
        .iter()
        .map(|site| (*site, 0, None))
        .collect();
    while let Some(((_, site), depth, above)) = stack.pop() {
        let at = visited.len();
        visited.push((site, above));
        match site {
            Site::Node(node) => {
                let row = plan.node(node);
                let mut inner = depth;
                for binding in row.bindings.iter().map(|id| plan.binding(id)) {
                    if binding.kind != BindingKind::Prop || binding.id != PropId::Virtualized as u16
                    {
                        continue;
                    }
                    let code = plan.read_code(plan.code(binding.expr)).0;
                    if code == constant(0) {
                        continue;
                    }
                    if code != constant(1) {
                        return Err(invalid(
                            "a nested virtualized list needs a constant `virtualized=true`",
                        ));
                    }
                    if depth > 0 {
                        return Err(invalid("virtualized lists nest one level deep"));
                    }
                    nested = true;
                    inner = 1;
                    lists.push(at);
                }
                stack.extend(
                    sites
                        .children(Some(node), row.arm)
                        .iter()
                        .map(|s| (*s, inner, Some(at))),
                );
            }
            Site::Region(region) => {
                for arm in plan.region(region).arms.iter() {
                    stack.extend(
                        sites
                            .children(None, Some(arm))
                            .iter()
                            .map(|s| (*s, depth, Some(at))),
                    );
                }
            }
        }
    }
    if !nested {
        return Ok(None);
    }
    let mut paths = InnerSites::default();
    for list in lists {
        let mut at = Some(list);
        while let Some(i) = at {
            let (site, above) = visited[i];
            let fresh = match site {
                Site::Node(node) => paths.nodes.insert(node),
                Site::Region(region) => paths.regions.insert(region),
            };
            if !fresh {
                break;
            }
            at = above;
        }
    }
    Ok(Some(Rc::new(paths)))
}

/// The plan sites on a path from a row's root down to an inner virtualized
/// list, that list's own included: a walk looking for inner lists (their
/// pins, positions, snapshots) enters nothing else.
#[derive(Debug, Default)]
pub(in crate::instance) struct InnerSites {
    nodes: std::collections::HashSet<NodesId>,
    regions: std::collections::HashSet<RegionsId>,
}

impl InnerSites {
    /// Whether an inner list can be at or under `child`.
    pub(in crate::instance) fn may_hold(&self, child: &Child) -> bool {
        match child {
            Child::Node(node) => self.nodes.contains(&node.node),
            Child::Region(region) => self.regions.contains(&region.region),
        }
    }
}

/// Inherited typography may change without changing a row-body expression.
pub(in crate::instance) fn invalidate_typography(
    children: &mut [Child],
    u: &mut Update<'_>,
    frames: &[Frame],
) -> Result<(), InstanceError> {
    for child in children {
        match child {
            Child::Node(node) => {
                if let Some(collection) = super::state::list_mut(&mut node.rare) {
                    collection.operate(|c| c.invalidate_measurements(u, frames))?;
                    for row in &mut collection.mounted {
                        let mut inner = frames.to_vec();
                        inner.push(row.row.frame.clone());
                        invalidate_typography(&mut row.row.roots, u, &inner)?;
                    }
                }
                invalidate_typography(&mut node.children, u, frames)?;
            }
            Child::Region(region) => match &mut region.active {
                Active::Arm { roots, frame, .. } => {
                    let mut inner = frames.to_vec();
                    inner.push(frame.scope());
                    invalidate_typography(roots, u, &inner)?;
                }
                Active::Rows { rows } => {
                    for row in rows {
                        let mut inner = frames.to_vec();
                        inner.push(row.frame.clone());
                        invalidate_typography(&mut row.roots, u, &inner)?;
                    }
                }
            },
        }
    }
    Ok(())
}

impl Tree {
    pub(crate) fn reorder_collection(&self, view: ViewId) -> Option<&Collection> {
        find_collection(&self.children, view)
    }
    pub(crate) fn edit_collection<T>(
        &mut self,
        view: ViewId,
        u: &mut Update<'_>,
        mut edit: impl FnMut(&mut Collection, &mut Update<'_>, &[Frame]) -> Result<T, InstanceError>,
    ) -> Result<Option<T>, InstanceError> {
        edit_walk(&mut self.children, view, u, &[], &mut edit)
    }
}
fn edit_walk<T>(
    children: &mut [Child],
    view: ViewId,
    u: &mut Update<'_>,
    frames: &[Frame],
    edit: &mut impl FnMut(&mut Collection, &mut Update<'_>, &[Frame]) -> Result<T, InstanceError>,
) -> Result<Option<T>, InstanceError> {
    for child in children {
        let found = match child {
            Child::Node(n) => {
                if let Some(c) = n.collection_mut() {
                    if c.view == view {
                        return c.operate(|c| edit(c, u, frames)).map(Some);
                    }
                    // Enabled nested virtual collections are forbidden. Ordinary
                    // row descendants cannot own another private collection.
                }
                edit_walk(&mut n.children, view, u, frames, edit)?
            }
            Child::Region(r) => match &mut r.active {
                Active::Arm { roots, frame, .. } => {
                    let mut inner = frames.to_vec();
                    inner.push(frame.scope());
                    edit_walk(roots, view, u, &inner, edit)?
                }
                Active::Rows { rows } => {
                    let mut found = None;
                    for row in rows {
                        let mut inner = frames.to_vec();
                        inner.push(row.frame.clone());
                        found = edit_walk(&mut row.roots, view, u, &inner, edit)?;
                        if found.is_some() {
                            break;
                        }
                    }
                    found
                }
            },
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

fn push_children_bounded<'a>(
    stack: &mut Vec<&'a Child>,
    children: &'a [Child],
    limit: usize,
) -> Result<(), &'static str> {
    if children.len() > limit.saturating_sub(stack.len()) {
        return Err("collection stack capacity");
    }
    stack.extend(children.iter().rev());
    Ok(())
}
fn push_active_bounded<'a>(
    stack: &mut Vec<&'a Child>,
    active: &'a Active,
    limit: usize,
) -> Result<(), &'static str> {
    match active {
        Active::Arm { roots, .. } => push_children_bounded(stack, roots, limit),
        Active::Rows { rows } => {
            for row in rows.iter().rev() {
                push_children_bounded(stack, &row.roots, limit)?;
            }
            Ok(())
        }
    }
}
fn first_root_bounded<'a>(
    children: &'a [Child],
    stack: &mut Vec<&'a Child>,
    limit: usize,
) -> Result<ViewId, &'static str> {
    stack.clear();
    push_children_bounded(stack, children, limit)?;
    let mut visited = 0usize;
    while let Some(child) = stack.pop() {
        visited = visited.checked_add(1).ok_or("collection root overflow")?;
        if visited > limit {
            return Err("collection root capacity");
        }
        match child {
            Child::Node(n) => return Ok(n.view),
            Child::Region(r) => push_active_bounded(stack, &r.active, limit)?,
        }
    }
    Err("collection row has no authored root")
}

/// The mounted collections as a batch's JSON, through [`super::super::LISTS`].
pub(in crate::instance) fn collections_json(tree: &Tree) -> String {
    super::snapshots_json(&tree.collections())
}
