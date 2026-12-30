//! The tree of the view: the arms that show, what encloses a row, and what a parent holds.
use super::*;

/// The element around another one, and the innermost arm there.
pub(crate) type Place = (Option<exact_plan::NodesId>, Option<ArmsId>);

impl Plan<'_> {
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

    /// The caller's arm for a fill that shows once. The state of a fill that shows more often
    /// belongs to each place, not to the caller's visit.
    pub(crate) fn single_fill_arm(&self, site: &exact_plan::ComponentUsesRow) -> Option<ArmsId> {
        (!self.keyed_fills().contains(&site.def))
            .then(|| self.caller_arm(site))
            .flatten()
    }

    // Plan validation requires a node or region to share its parent's arm.
    // Follow only region edges to visit each enclosing arm once, innermost first.
    pub(crate) fn arm_path(
        &self,
        mut arm: Option<ArmsId>,
    ) -> impl Iterator<Item = (ArmsId, RegionsId)> + '_ {
        std::iter::from_fn(move || {
            let id = arm?;
            #[cfg(test)]
            crate::census::record_visit(&self.facts.publication_work.arm_visits);
            let region = self.arm(id).region;
            arm = self.region(region).arm;
            Some((id, region))
        })
    }

    /// For each arm, whether `holds` is true of it and of every arm around it. A scan of all
    /// nodes asks this once and not once for each node.
    pub(crate) fn arms_where(&self, holds: impl Fn(ArmsId, RegionsId) -> bool) -> Vec<bool> {
        let mut known = vec![None; self.arms.len()];
        let mut path = Vec::new();
        for start in 0..known.len() {
            let mut outer = true;
            for (arm, region) in self.arm_path(Some(ArmsId(start as u32))) {
                if let Some(verdict) = known[arm.0 as usize] {
                    outer = verdict;
                    break;
                }
                path.push((arm, region));
            }
            for (arm, region) in path.drain(..).rev() {
                outer = outer && holds(arm, region);
                known[arm.0 as usize] = Some(outer);
            }
        }
        known.into_iter().flatten().collect()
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

    /// The entry of [`Self::lexical_arms`] that an item read `depth` rows out names.
    pub(crate) fn lexical_arm(
        &self,
        arm: Option<ArmsId>,
        depth: usize,
    ) -> Option<(ArmsId, RegionsId)> {
        if self.component_use_frames.is_empty() {
            return self.arm_path(arm).nth(depth);
        }
        self.lexical_arms(arm).get(depth).copied()
    }

    /// The call whose children `arm` holds.
    pub(crate) fn fill_call(&self, arm: ArmsId) -> Option<&exact_plan::ComponentUsesRow> {
        let callers = self.facts.view.places.slot_callers.get_or_init(|| {
            self.component_use_frames
                .iter()
                .filter_map(|frame| Some((frame.slot_arm?, frame.use_id)))
                .collect()
        });
        callers.get(&arm).map(|id| self.component_use(*id))
    }

    /// Where elements show: around each of `sites`, and around each call whose shared body, or
    /// whose children, hold one. The count is that of the elements, with one for each such call
    /// and without the rows of a `for`.
    pub(crate) fn places_of(&self, sites: &[usize]) -> (Vec<Place>, usize) {
        let node = |&site: &usize| self.node(exact_plan::NodesId(site as u32));
        let mut pending: Vec<_> = sites.iter().map(node).map(|n| (n.parent, n.arm)).collect();
        let (mut places, mut seen, mut bodies) = (Vec::new(), BTreeSet::new(), 0);
        while let Some((parent, arm)) = pending.pop() {
            places.push((crate::mode::dom_parent(self, parent, arm), arm));
            let root = self.arm_path(arm).last();
            let Some((root, _)) = root.filter(|(root, _)| seen.insert(*root)) else {
                continue;
            };
            let calls = self.component_uses.iter();
            let calls = calls.filter(|call| self.component_defs[call.def.0 as usize].arm == root);
            let calls = calls.chain(self.fill_call(root));
            let inner = pending.len();
            pending.extend(calls.map(|call| (call.parent, self.caller_arm(call))));
            bodies += usize::from(pending.len() > inner);
        }
        let shown = places.len() - bodies;
        (places, shown)
    }

    /// Children need an occurrence key when a component shows them in a loop, at several
    /// outlets, or through another component that repeats them.
    pub(crate) fn keyed_fills(&self) -> &BTreeSet<ComponentDefsId> {
        self.facts.view.places.keyed_fills.get_or_init(|| {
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

    /// Whether `arm` is in the children of a call whose component shows them more than once.
    pub(crate) fn in_keyed_fill(&self, arm: Option<ArmsId>) -> bool {
        let call = (self.arm_path(arm).last()).and_then(|(root, _)| self.fill_call(root));
        call.is_some_and(|call| self.keyed_fills().contains(&call.def))
    }

    /// Every arm around children that a component shows more than once.
    pub(crate) fn keyed_fill_arms(&self) -> impl Iterator<Item = ArmsId> + '_ {
        self.component_use_frames
            .iter()
            .filter_map(|frame| self.fill_call(frame.slot_arm?))
            .filter(|u| self.keyed_fills().contains(&u.def))
            .flat_map(|u| self.lexical_arms(self.caller_arm(u)))
            .map(|(arm, _)| arm)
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
        let single = self.facts.view.places.single_arms.get_or_init(|| {
            self.arms_where(|_, region| self.region(region).kind != RegionKind::Each)
        });
        arm.is_some_and(|arm| !single[arm.0 as usize])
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

    fn children_index(&self) -> &ChildrenIndex {
        self.facts.view.places.children.get_or_init(|| {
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
        })
    }

    // Inline text supplies the content instead of walking the children. Only the serial
    // walk knows which calls and arms it skips when reporting unaccounted bindings.
    pub(crate) fn has_text_with_children(&self) -> bool {
        self.children_index().keys().any(|(parent, _)| {
            parent.is_some_and(|id| first_prop(self, &self.node(id), PropId::Text).is_some())
        })
    }

    pub(crate) fn children_all(
        &self,
        parent: Option<exact_plan::NodesId>,
        arm: Option<ArmsId>,
    ) -> &Children {
        static EMPTY: Children = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        if arm.is_some_and(|id| !self.baked_arm(id)) {
            return &EMPTY;
        }
        self.children_index().get(&(parent, arm)).unwrap_or(&EMPTY)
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

    /// Whether a region, component, slot or head outside any arm comes before `order` in a parent.
    /// The markup leaves a head out, and the first update puts its place holder in.
    pub(crate) fn rows_before(&self, parent: Option<exact_plan::NodesId>, order: u32) -> bool {
        let (nodes, regions, uses, slots) = self.children_all(parent, None);
        let head = |node: exact_plan::NodesRow| {
            node.node_type == exact_kernel_style::NodeType::Head as u8 && node.order < order
        };
        nodes
            .iter()
            .any(|i| head(self.node(exact_plan::NodesId(*i as u32))))
            || regions.iter().any(|i| self.regions[*i].order < order)
            || uses.iter().any(|i| self.component_uses[*i].order < order)
            || slots.iter().any(|i| self.component_slots[*i].order < order)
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
