//! @ref LLP 1010 §6.5 — rows measured in the commit that lays them out: where
//! the kernel lays a list's rows out, the runner reads their sizes after the
//! host's layout and before the list's snapshot is written, so no batch shows
//! a mounted row at a size the runner does not count.
use super::*;
use exact_kernel::{Frame, Kernel};

impl Tree {
    /// Each mounted list's rows that the last layout settled, measured
    /// ([`Collection::measure_laid_out`]); whether any snapshot changed.
    pub(crate) fn measure_laid_out(&mut self, kernel: &Kernel) -> Result<bool, InstanceError> {
        if !self.has_collections {
            return Ok(false);
        }
        let mut changed = false;
        let mut stack: Vec<_> = self.children.iter_mut().collect();
        while let Some(child) = stack.pop() {
            match child {
                Child::Node(node) => {
                    if let Some(collection) = super::state::list_mut(&mut node.rare) {
                        changed |= collection.operate(|c| c.measure_laid_out(kernel))?;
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
        Ok(changed)
    }
}

impl Collection {
    /// Each mounted, displayed row whose laid-out size the index does not
    /// hold, taken as a report's measurement is, with the last accepted
    /// geometry standing for the report's: anchored by the rules a report
    /// keeps, or, before any report, opening at the end on the measured
    /// extent. A row counts only where layout settled it (no estimated text,
    /// no size a host has yet to report) at the cross size the host last
    /// reported, or at any before a first report. It builds and retires no
    /// row and fires no edge: the rows' sizes move no spacer, which counts
    /// only rows not mounted, so the layout already shows what it measures.
    /// A lead or trail item is still measured by reports. Whether the
    /// snapshot changed (`live` is the snapshot's too).
    pub(super) fn measure_laid_out(&mut self, kernel: &Kernel) -> Result<bool, InstanceError> {
        // Skip a reorder's preview, a group's incoming gap and a drag's hidden row: they move rows reports measure
        if self.preview.is_some() || self.incoming.is_some() || self.hidden.is_some() {
            return Ok(false);
        }
        let cross = self.geometry.as_ref().map(|g| g.cross);
        let mut measurements = Vec::new();
        let mut provisional = Vec::new();
        for row in &self.mounted {
            if row.undisplayed {
                continue;
            }
            let Some(node) = kernel.node(row.wrapper) else {
                continue;
            };
            let main = |frame: Frame| match self.axis {
                ListAxis::Vertical => (frame.height, frame.width),
                ListAxis::Horizontal => (frame.width, frame.height),
            };
            let gap = self.gap_after(Some(row));
            // Most rows each layout: the size the index holds, read without walking the row
            let size = f64::from(main(node.frame).0);
            if self.index.noise_at(row.position, size + gap) {
                continue;
            }
            let Some((frame, unsettled)) = kernel.laid_out_frame(node.key) else {
                continue;
            };
            let (size, across) = main(frame);
            let size = f64::from(size);
            // Skip a size no report could carry (`CollectionFeedback::validate`), leaving the row to reports
            if !size.is_finite()
                || size < 0.0
                || cross.is_some_and(|c| (f64::from(across) - c).abs() > 0.01)
            {
                continue;
            }
            if !unsettled && !kernel.awaits_host_size(node.key) {
                measurements.push(RowMeasurement {
                    view: row.wrapper,
                    epoch: row.epoch,
                    size,
                });
            } else if size > 0.0 {
                // Keep the index aligned with a positive fallback frame in the
                // same commit without marking the row measured (LLP 1010 §6.5).
                let with_gap = size + gap;
                if !self.index.is_measured_at(row.position)
                    && self
                        .index
                        .height(row.position)
                        .is_none_or(|h| (h - with_gap).abs() > index::MEASURE_NOISE)
                {
                    provisional.push((row.position, with_gap));
                }
            }
        }
        if measurements.is_empty() && provisional.is_empty() {
            return Ok(false);
        }
        let by_view: BTreeMap<ViewId, usize> = (self.mounted.iter().enumerate())
            .map(|(i, r)| (r.wrapper, i))
            .collect();
        let previous = self.snapshot();
        self.with_gaps(&mut measurements, &by_view);
        self.measure_again_across(&by_view, &mut measurements)?;
        let mut first = self.first_measured(&measurements, &by_view);
        for &(pos, _) in &provisional {
            if self.index.estimated(pos) {
                if let Some(key) = self.index.shared_key(pos) {
                    first.push(Rc::clone(key));
                }
            }
        }
        let anchor = match self.geometry.as_ref().map(|g| (g.offset, g.port_main)) {
            // Take no anchor for a request under way, whose next report re-aims on the measured rows (`settle_target`),
            // or for a port whose place the host's animation left unknown, whose next report says where it is
            _ if self.port_unknown || (self.target.is_some() && !self.request_waits()) => None,
            Some((offset, port)) => Some(match self.restoring(offset, false) {
                Some(anchor) => anchor,
                None => self.report_anchor(offset, port, self.padding(), false, &first)?,
            }),
            None => None,
        };
        for measurement in measurements {
            self.measure(&by_view, measurement)?;
        }
        for (pos, with_gap) in provisional {
            self.index
                .set_provisional_height_at(pos, with_gap)
                .map_err(index_error)?;
        }
        self.restore(anchor, false)?;
        self.start_at_end();
        // The last report's port with the rows now measured: an opening at rest at its end opens, and rows that
        // show settled make the list live, as that report would have, since a host whose port did not move sends
        // no other. Owing a correction, neither: the host's report after it lands does both
        self.settle_start();
        self.note_settled();
        if self.snapshot() == previous {
            return Ok(false);
        }
        self.bump_revision()?;
        Ok(true)
    }

    /// Continue realizing newly visible rows after `measure_laid_out` updated
    /// mounted row sizes in the same commit: when unmeasured rows lay out
    /// shorter than their estimate, `window.visible` expands into unmounted
    /// rows before the host ever sees the batch. Realizes only those newly
    /// visible rows (bounded by `fill.limit` when `fill.glimpse` is set, with
    /// no optional lead rows otherwise), preserving any anchor correction
    /// already planned for the current scroll sequence.
    pub(super) fn continue_visible(
        &mut self,
        u: &mut Update<'_>,
        frames: &[crate::vm::Frame],
        fill: CollectionFill,
    ) -> Result<bool, InstanceError> {
        if self.fixed.is_some()
            || self.at_end
            || self.port_unknown
            || self.animating
            || self.target.is_some()
            || self.preview.is_some()
            || self.incoming.is_some()
            || self.hidden.is_some()
            || self.correction.is_some_and(|c| c.from.is_none())
            || fill.create_only
            || fill.no_build
        {
            return Ok(false);
        }
        if fill.glimpse && fill.limit.is_none_or(|limit| limit == 0) {
            return Ok(false);
        }
        // An unlimited report builds overscan too; do not expand overscan on
        // unmeasured host-size fallbacks (e.g. native switches before
        // `set_intrinsics`), which would mount extra rows before real sizes land.
        if fill.limit.is_none()
            && self
                .mounted
                .iter()
                .any(|m| !m.undisplayed && !self.index.is_measured_at(m.position))
        {
            return Ok(false);
        }
        let Some(g) = self.geometry.as_ref() else {
            return Ok(false);
        };
        let pins = self.pins();
        let focus = self.pin(pins[0]);
        let interaction = self.pin(pins[1]);
        let window = self
            .index
            .window_led(
                g.offset,
                g.port_main,
                lead(g.port_main, fill),
                [focus.as_deref(), interaction.as_deref()],
            )
            .map_err(index_error)?;
        let has_unmounted = window.visible.clone().any(|p| {
            self.index
                .key(p)
                .is_some_and(|key| !self.mounted.iter().any(|m| &*m.ident == key))
        });
        if !has_unmounted {
            return Ok(false);
        }
        let previous = self.snapshot();
        let prev_slack = self.slack_spacer.map_or(0.0, |(_, h)| h);
        let leaving = if fill.glimpse {
            Leaving::Keep
        } else {
            Leaving::Report
        };
        self.realize_window_with_row(u, frames, false, fill, None, leaving)?;
        self.reveal_shown(u);
        self.settle_start();
        self.note_settled();
        let mut now = self.snapshot();
        now.scroll_sequence = previous.scroll_sequence;
        let slack_changed = (self.slack_spacer.map_or(0.0, |(_, h)| h) - prev_slack).abs() > 0.01;
        if slack_changed || previous != now {
            advance(&mut self.revision)?;
            self.offset_revision = self.revision;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

impl Tree {
    /// Continue realizing newly visible rows for list `view` after layout
    /// updated mounted row heights (`Collection::continue_visible`).
    pub(crate) fn continue_collection_visible(
        &mut self,
        u: &mut Update<'_>,
        view: ViewId,
        fill: CollectionFill,
    ) -> Result<bool, InstanceError> {
        if !self.has_collections {
            return Ok(false);
        }
        let changed = continue_walk(&mut self.children, u, &[], view, fill)?.unwrap_or(false);
        Ok(changed)
    }
}

fn continue_walk(
    children: &mut [Child],
    u: &mut Update<'_>,
    frames: &[crate::vm::Frame],
    view: ViewId,
    fill: CollectionFill,
) -> Result<Option<bool>, InstanceError> {
    for child in children {
        let found = match child {
            Child::Node(node) => {
                if let Some(collection) = super::state::list_mut(&mut node.rare) {
                    if collection.view == view {
                        return collection
                            .operate(|c| c.continue_visible(u, frames, fill))
                            .map(Some);
                    }
                    if let Some(sites) = collection.inner.clone() {
                        for row in &mut collection.mounted {
                            if !row.row.roots.iter().any(|c| sites.may_hold(c)) {
                                continue;
                            }
                            let mut inner = frames.to_vec();
                            inner.push(row.row.frame.clone());
                            if let Some(result) =
                                continue_walk(&mut row.row.roots, u, &inner, view, fill)?
                            {
                                return Ok(Some(result));
                            }
                        }
                    }
                }
                if node.contains_collections {
                    continue_walk(&mut node.children, u, frames, view, fill)?
                } else {
                    None
                }
            }
            Child::Region(region) if region.contains_collections => match &mut region.active {
                Active::Arm { roots, frame, .. } => {
                    let mut inner = frames.to_vec();
                    inner.push(frame.scope());
                    continue_walk(roots, u, &inner, view, fill)?
                }
                Active::Rows { rows } => {
                    for row in rows {
                        let mut inner = frames.to_vec();
                        inner.push(row.frame.clone());
                        if let Some(result) = continue_walk(&mut row.roots, u, &inner, view, fill)?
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
